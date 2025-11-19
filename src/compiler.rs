use std::cmp::PartialEq;
use std::error::Error;
use std::fmt::{Debug, Display, Formatter};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::num::ParseIntError;

#[derive(Default, Debug, PartialEq)]
enum OpcodeFunc {
    #[default]
    None,
    Call,
    Ret,
    SetReg,
    Add,
    Org
}

impl OpcodeFunc {
    fn base_pattern(&self) -> u16 {
        match self {
            Self::Ret => 0x00EE,
            Self::SetReg => 0x6000,
            Self::Add => 0x8004,
            Self::Call => 0x2000,
            _ => 0x0000
        }
    }
}

impl OpcodeFunc {
    fn try_from_asm(asm_ln: &str) -> Result<Self, ErrorKind> {
        match asm_ln.trim() {
            "call" => Ok(Self::Call),
            "ret" => Ok(Self::Ret),
            "ld" => Ok(Self::SetReg),
            "add" => Ok(Self::Add),
            ".org" => Ok(Self::Org),
            _ => Err(ErrorKind::UnknownInstruction)
        }
    }
}

#[derive(Default, Debug)]
struct Opcode {
    func: OpcodeFunc,
    attributes: [Option<usize>; 3]
}

impl Into<[u8; 2]> for &Opcode {
    fn into(self) -> [u8; 2] {
        let mut instr = self.func.base_pattern();
        let attrs: Vec<usize> = self.attributes.iter()
            .filter_map(|val| *val).collect();

        match self.func {
            OpcodeFunc::SetReg => {
                let reg = attrs[0] as u16;
                let value = attrs[1] as u16;
                instr |= (reg << 8) | value;
            },
            OpcodeFunc::Call => {
                let addr = attrs[0] as u16;
                instr |= addr;
            },
            OpcodeFunc::Add => {
                let reg1 = attrs[0] as u16;
                let reg2 = attrs[1] as u16;
                instr |= (reg1 << 8) | (reg2 << 4);
            },
            _ => ()
        }

        [(instr >> 8) as u8, instr as u8]
    }
}

#[derive(Debug)]
pub enum ErrorKind {
    UnknownInstruction,
    InvalidOperand,
    IoError,
    StackOverflow,
    AddressOutOfBounds,
    UndefinedError
}

pub struct CompilerError {
    pub line: usize,
    pub error: ErrorKind
}

impl Display for CompilerError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Error in line {}: {:?}", self.line, self.error)
    }
}

impl Debug for CompilerError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Error in line {}: {:?}", self.line, self.error)
    }
}

impl Error for CompilerError {}

#[derive(Default, Debug)]
struct AddressStack {
    stack: [u16; 16],
    ptr: Option<usize>
}

impl AddressStack {
    fn push(&mut self, addr: u16) -> Result<(), ErrorKind> {
        match self.ptr {
            None => self.ptr = Some(0),
            Some(15) => return Err(ErrorKind::StackOverflow),
            Some(ptr) => self.ptr = Some(ptr + 1)
        }
        self.stack[self.ptr.unwrap()] = addr;

        Ok(())
    }

    fn pop(&mut self) -> Option<u16> {
        match self.ptr {
            None => None,
            Some(0) => {
                self.ptr = None;
                Some(self.stack[0])
            },
            Some(ptr) => {
                let addr = self.stack[ptr];
                self.ptr = Some(ptr - 1);
                Some(addr)
            }
        }
    }
}

#[derive(Debug)]
pub struct Compiler {
    addr_stack: AddressStack,
    cur_addr: u16,
    memory: [u8; 4096]
}

impl Default for Compiler {
    fn default() -> Self {
        Self {
            addr_stack: AddressStack::default(),
            cur_addr: 0,
            memory: [0; 4096]
        }
    }
}

impl Compiler {
    pub fn compile_to_fs(&mut self, path: &str) -> Result<(), CompilerError> {
        self.compile(path)?;
        let path = path.replace(".asm", ".cp8");
        let f = File::create(path)
            .map_err(|_| CompilerError { line: 0, error: ErrorKind::IoError })?;
        let mut buf = BufWriter::new(f);

        let entries: Vec<(u16, u8)> = self.memory.iter()
            .enumerate()
            .filter(|&(_, &val)| val != 0x00)
            .map(|(addr, &val)| { (addr as u16, val) }).collect();

        buf.write_all(&(entries.len() as u32).to_le_bytes())
            .map_err(|_| CompilerError { line: 0, error: ErrorKind::UndefinedError })?;
        for (addr, val) in entries {
            buf.write_all(&addr.to_le_bytes())
                .map_err(|_| CompilerError { line: addr as usize, error: ErrorKind::UndefinedError })?;
            buf.write(&[val])
                .map_err(|_| CompilerError { line: addr as usize, error: ErrorKind::UndefinedError })?;
        }

        buf.flush().expect("Error writing binary");
        println!("Compiled successfully");
        Ok(())
    }

    pub fn compile_to_mem(&mut self, path: &str, mem: &mut [u8; 4096]) -> Result<(), CompilerError> {
        self.compile(path)?;
        mem.copy_from_slice(&self.memory);
        Ok(())
    }

    fn parse_operand(operand: &str) -> Result<usize, ParseIntError> {
        let operand = operand.trim();
        let conv_operand = operand.strip_prefix("0x")
            .or_else(|| operand.strip_prefix("V"))
            .unwrap_or(operand);
        usize::from_str_radix(conv_operand, 16)
    }

    fn parse_line(line: &str) -> Result<Option<Opcode>, ErrorKind> {
        if line.trim().is_empty() {
            return Ok(None)
        }

        let (func, operands_str) = line.split_once(' ')
            .map(|(f, o)| (f, Some(o)))
            .unwrap_or((line, None));

        let func = OpcodeFunc::try_from_asm(func)?;

        let mut attrs: [Option<usize>; 3] = [None; 3];
        if let Some(operands) = operands_str {
            if !operands.contains(',') {
                let attr = Self::parse_operand(operands)
                    .map_err(|_| ErrorKind::InvalidOperand)?;
                attrs[0] = Some(attr);
            } else {
                for (i, attr) in operands.split(',').into_iter().enumerate() {
                    let parsed_attr = Self::parse_operand(attr)
                        .map_err(|_| ErrorKind::InvalidOperand)?;
                    attrs[i] = Some(parsed_attr);
                }
            }
        }

        let mut opcode = Opcode::default();
        opcode.attributes = attrs;
        opcode.func = func;
        Ok(Some(opcode))
    }

    fn handle_org(&mut self, addr: Option<usize>) -> Result<(), ErrorKind> {
        self.addr_stack.push(self.cur_addr)?;
        if let Some(addr) = addr {
            self.cur_addr = addr as u16;
        }

        Ok(())
    }

    fn handle_ret(&mut self) -> Result<(), ErrorKind> {
        self.cur_addr = self.addr_stack.pop()
            .ok_or(ErrorKind::InvalidOperand)?;
        Ok(())
    }

    fn write_instruction(&mut self, addr: u16, instr: [u8; 2]) -> Result<(), ErrorKind> {
        let addr = addr as usize;

        if addr > self.memory.len() {
            return Err(ErrorKind::AddressOutOfBounds);
        }

        self.memory[addr] = instr[0];
        self.memory[addr + 1] = instr[1];
        Ok(())
    }

    fn compile(&mut self, path: &str) -> Result<(), CompilerError> {
        let f = File::open(path)
            .map_err(|_| CompilerError { line: 0, error: ErrorKind::IoError })?;
        let buf = BufReader::new(f);

        for (line_n, line_result) in buf.lines().enumerate() {
            let line = line_result
                .map_err(|_| CompilerError { line: line_n+1, error: ErrorKind::IoError })?;

            if let Some(opcode) = Self::parse_line(&line)
                .map_err(|e| CompilerError { line: line_n+1, error: e })?
            {
                match opcode.func {
                    OpcodeFunc::Org => {
                        self.handle_org(opcode.attributes[0])
                            .map_err(|e| CompilerError { line: line_n+1, error: e })?;
                    },
                    OpcodeFunc::Ret => {
                        let instr: [u8; 2] = (&opcode).into();
                        self.write_instruction(self.cur_addr, instr)
                            .map_err(|e| CompilerError { line: line_n+1, error: e })?;
                        self.cur_addr += 2;
                        self.handle_ret()
                            .map_err(|e| CompilerError { line: line_n+1, error: e })?;
                    },
                    _ => {
                        let instr: [u8; 2] = (&opcode).into();
                        self.write_instruction(self.cur_addr, instr)
                            .map_err(|e| CompilerError { line: line_n+1, error: e })?;
                        self.cur_addr += 2;
                    }
                }
            }
        }

        Ok(())
    }
}