//! Linear instruction walk over EVM bytecode.
//!
//! A linear sweep reads data sections as if they were code, so callers treat
//! what it finds as candidates. That is the right trade for selector and
//! pattern search; it is not a control-flow analysis.

/// Opcode values used by this crate.
pub mod op {
    pub const STOP: u8 = 0x00;
    pub const EQ: u8 = 0x14;
    pub const SLOAD: u8 = 0x54;
    pub const JUMPI: u8 = 0x57;
    pub const PUSH0: u8 = 0x5f;
    pub const PUSH1: u8 = 0x60;
    pub const PUSH4: u8 = 0x63;
    pub const PUSH32: u8 = 0x7f;
    pub const DUP1: u8 = 0x80;
    pub const DUP2: u8 = 0x81;
    pub const CREATE: u8 = 0xf0;
    pub const DELEGATECALL: u8 = 0xf4;
    pub const CREATE2: u8 = 0xf5;
    pub const INVALID: u8 = 0xfe;
    pub const SELFDESTRUCT: u8 = 0xff;
}

/// One decoded instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction<'a> {
    /// Byte offset of the opcode.
    pub pc: usize,
    pub opcode: u8,
    /// Push data, empty for non-push opcodes. Shorter than the opcode's width
    /// when the code ends mid-push.
    pub data: &'a [u8],
}

impl Instruction<'_> {
    /// Width of push data this opcode declares (0 for non-push opcodes and PUSH0).
    #[must_use]
    pub fn push_width(opcode: u8) -> usize {
        if (op::PUSH1..=op::PUSH32).contains(&opcode) {
            usize::from(opcode - op::PUSH1) + 1
        } else {
            0
        }
    }

    #[must_use]
    pub fn is_push(&self) -> bool {
        self.opcode == op::PUSH0 || Self::push_width(self.opcode) > 0
    }
}

/// Iterate instructions in order. A push cut short by the end of the code
/// yields its partial data and ends the walk.
pub fn instructions(code: &[u8]) -> impl Iterator<Item = Instruction<'_>> {
    let mut pc = 0;
    std::iter::from_fn(move || {
        let opcode = *code.get(pc)?;
        let start = pc + 1;
        let end = (start + Instruction::push_width(opcode)).min(code.len());
        let ins = Instruction {
            pc,
            opcode,
            data: &code[start..end],
        };
        pc = end;
        Some(ins)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_pushes_and_plain_opcodes() {
        let code = [op::PUSH1, 0x80, op::PUSH0, op::DUP1, op::PUSH4, 1, 2, 3, 4];
        let ins: Vec<_> = instructions(&code).collect();
        assert_eq!(ins.len(), 4);
        assert_eq!(ins[0].data, &[0x80]);
        assert!(ins[1].is_push() && ins[1].data.is_empty());
        assert_eq!((ins[2].pc, ins[2].opcode), (3, op::DUP1));
        assert_eq!((ins[3].pc, ins[3].data), (4, &[1u8, 2, 3, 4][..]));
    }

    #[test]
    fn a_truncated_push_ends_the_walk() {
        let code = [op::STOP, op::PUSH32, 0xaa, 0xbb];
        let ins: Vec<_> = instructions(&code).collect();
        assert_eq!(ins.len(), 2);
        assert_eq!(ins[1].data, &[0xaa, 0xbb]);
    }

    #[test]
    fn empty_code_has_no_instructions() {
        assert_eq!(instructions(&[]).count(), 0);
    }
}
