use std::fs::File;
use std::io::{Read};
use crate::compiler::Compiler;

mod compiler;

struct CPU {
    registers: [u8; 16],
    pc: usize,
    ram: [u8; 4096],
    stack: [u16; 16],
    stack_ptr: usize
}

impl CPU {
    fn call(&mut self, addr: u16) {
        let sp = self.stack_ptr;
        let stack = &mut self.stack;

        if sp > stack.len() {
            panic!("Stack overflow");
        }

        stack[sp] = self.pc as u16;
        self.stack_ptr += 1;
        self.pc = addr as usize;
        println!("call 0x{addr:02X}");
    }

    fn ret(&mut self) {
        if self.stack_ptr == 0 {
            panic!("Stack underflow");
        }

        self.stack_ptr -= 1;
        let addr = self.stack[self.stack_ptr];
        self.pc = addr as usize;
        println!("return to 0x{addr:02X}");
    }

    fn run(&mut self) {
        loop {
            let opcode = self.read_opcode();
            self.pc += 2;

            let c = ((opcode & 0xF000) >> 12) as u8;
            let x = ((opcode & 0x0F00) >> 8) as u8;
            let y = ((opcode & 0x00F0) >> 4) as u8;
            let d = ((opcode & 0x000F) >> 0) as u8;

            let nn = (opcode & 0x00FF) as u8;
            let nnn = opcode & 0x0FFF;

            match (c, x, y, d) {
                (0x6, x, _, _) => self.set(x as usize, nn),
                (0x8, _, _, 4) => self.add_vx(x, y),
                (0, 0, 0xE, 0xE) => self.ret(),
                (0x2, _, _, _) => self.call(nnn),
                (0, 0, 0, 0) => { return; },
                _ => todo!("unimplemented opcode")
            }
        }
    }

    fn read_opcode(&self) -> u16 {
        let p = self.pc;

        let op_byte1 = self.ram[p] as u16;
        let op_byte2 = self.ram[p+1] as u16;

        op_byte1 << 8 | op_byte2
    }

    fn set(&mut self, vx: usize, val: u8) {
        self.registers[vx] = val;
        println!("set {vx} to {val}")
    }
    
    fn add_vx(&mut self, x: u8, y: u8) {
        let arg1 = self.registers[x as usize];
        let arg2 = self.registers[y as usize];

        let (val, is_overflow) = arg1.overflowing_add(arg2);
        if is_overflow {
            self.registers[0xF] = 1;
        } else {
            self.registers[0xF] = 0;
        }

        self.registers[x as usize] = val;

        println!("add {} + {} = {} (overflow={})",
                 arg1,
                 arg2,
                 self.registers[x as usize],
                 self.registers[0xF]
        );
    }
}

fn load_app(app: &str, mem: &mut [u8; 4096]) {
    let mut f = File::open(app).unwrap();

    let mut count_bytes = [0u8; 4];
    f.read_exact(&mut count_bytes).unwrap();
    let count = u32::from_le_bytes(count_bytes);

    for _ in 0..count {
        let mut addr_byte = [0u8; 2];
        let mut instr_byte = [0u8; 1];

        f.read_exact(&mut addr_byte).expect("TODO: panic message");
        f.read_exact(&mut instr_byte).expect("TODO: panic message");

        let addr = u16::from_le_bytes(addr_byte) as usize;
        let instr = instr_byte[0];
        mem[addr] = instr;
    }
}

fn main() {
    let mut compiler = Compiler::default();
    let mut mem: [u8; 4096] = [0; 4096];
    compiler.compile_to_mem("reg.asm", &mut mem).expect("Error");
    compiler.compile_to_mem("calc.asm", &mut mem).expect("Error");

    let mut cpu = CPU {
        registers: [0; 16],
        pc: 0,
        ram: mem,
        stack: [0; 16],
        stack_ptr: 0
    };

    cpu.run();
}
