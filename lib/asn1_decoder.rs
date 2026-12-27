// SPDX-License-Identifier: GPL-2.0-or-later
/* Decoder for ASN.1 BER/DER/CER encoded bytestream
 *
 * Copyright (C) 2012 Red Hat, Inc. All Rights Reserved.
 * Written by David Howells (dhowells@redhat.com)
 */

use core::ffi::{c_char, c_int, c_uint, c_void, CStr};

const EMSGSIZE: c_int = 90;
const EBADMSG: c_int = 74;

const ASN1_EOC: u8 = 0;
const ASN1_LONG_TAG: u8 = 31;
const ASN1_CONS_BIT: u8 = 0x20;
const ASN1_INDEFINITE_LENGTH: usize = 0x80;

// The opcodes of include/linux/asn1_ber_bytecode.h. The tag-matching ones come
// first and their bits have these meanings.
const OP_MATCH_SKIP: u8 = 0x01;
const OP_MATCH_ACT: u8 = 0x02;
const OP_MATCH_JUMP: u8 = 0x04;
const OP_MATCH_ANY: u8 = 0x08;
const OP_MATCH_COND: u8 = 0x10;
/// The last opcode that wants a tag from the data.
const OP_LAST_MATCH: u8 = 0x1b;
const OP_COND_FAIL: u8 = 0x1c;
const OP_COMPLETE: u8 = 0x1d;
const OP_ACT: u8 = 0x1e;
const OP_MAYBE_ACT: u8 = 0x1f;
const OP_END_SEQ: u8 = 0x20;
const OP_END_SET_OF_ACT: u8 = 0x27;
const OP_END_SET: u8 = 0x01;
const OP_END_OF: u8 = 0x02;
const OP_END_ACT: u8 = 0x04;
const OP_RETURN: u8 = 0x28;

/// The length of an operation: the opcode and its tag, jump target and action.
/// 0 is for a reserved opcode.
const fn op_length(op: u8) -> usize {
    match op {
        0x00..=0x05 | 0x08..=0x0b | 0x11 | 0x13 | 0x15 | 0x18..=OP_LAST_MATCH => {
            1 + (op & OP_MATCH_ANY == 0) as usize
                + (op & OP_MATCH_ACT != 0) as usize
                + (op & OP_MATCH_JUMP != 0) as usize
        }
        OP_COND_FAIL | OP_COMPLETE | OP_RETURN => 1,
        OP_ACT | OP_MAYBE_ACT => 2,
        OP_END_SEQ..=OP_END_SET_OF_ACT => {
            1 + (op & OP_END_OF != 0) as usize + (op & OP_END_ACT != 0) as usize
        }
        _ => 0,
    }
}

const FLAG_INDEFINITE_LENGTH: u8 = 0x01;
const FLAG_MATCHED: u8 = 0x02;
/// Last tag matched.
const FLAG_LAST_MATCHED: u8 = 0x04;
/// Corresponds to CONS bit in the opcode tag - ie. whether or not we are going
/// to parse a compound type.
const FLAG_CONS: u8 = 0x20;

const NR_CONS_STACK: usize = 10;
const NR_JUMP_STACK: usize = 10;

/// `asn1_action_t`.
type Action = unsafe extern "C" fn(*mut c_void, usize, u8, *const c_void, usize) -> c_int;

/// `struct asn1_decoder`.
#[repr(C)]
pub struct Asn1Decoder {
    machine: *const u8,
    machlen: usize,
    actions: *const Action,
}

extern "C" {
    // The messages, in asn1_decoder_helpers.c.
    fn lupos_asn1_debug(msg: *const c_char, pc: usize, dp: usize, optag: u8, tag: u8, len: usize);
    fn lupos_asn1_stacks_not_empty(jsp: c_uint, csp: c_uint);
    fn lupos_asn1_reserved_opcode(op: c_uint, pc: usize);
}

/// Why decoding stopped.
enum Stop {
    /// The data or the machine is bad.
    Bad(&'static CStr),
    /// Return this to the caller.
    Code(c_int),
}

const DATA_OVERRUN: Stop = Stop::Bad(c"Data overrun error");
const MACHINE_OVERRUN: Stop = Stop::Bad(c"Machine overrun error");
const UNEXPECTED_TAG: Stop = Stop::Bad(c"Unexpected tag");
const MISSING_EOC: Stop = Stop::Bad(c"Missing EOC in indefinite len cons");
const INVALID_EOC: Stop = Stop::Bad(c"Invalid length EOC");
const LENGTH_TOO_LONG: Stop = Stop::Bad(c"Unsupported length");
const INDEFINITE_PRIMITIVE: Stop = Stop::Bad(c"Indefinite len primitive not permitted");

/// Find the length of the indefinite length object at `start`. `data` ends at
/// the end of the innermost containing element.
fn find_indefinite_length(data: &[u8], start: usize) -> Result<usize, Stop> {
    let mut dp = start;
    let mut indef_level = 1;

    loop {
        match data.len() - dp {
            0 => return Err(MISSING_EOC),
            1 => return Err(DATA_OVERRUN),
            _ => {}
        }

        // Extract a tag from the data.
        let tag = data[dp];
        dp += 1;
        if tag == ASN1_EOC {
            // It appears to be an EOC.
            if data[dp] != 0 {
                return Err(INVALID_EOC);
            }
            dp += 1;
            indef_level -= 1;
            if indef_level <= 0 {
                return Ok(dp - start);
            }
            continue;
        }

        if tag & 0x1f == ASN1_LONG_TAG {
            loop {
                if data.len() - dp < 2 {
                    return Err(DATA_OVERRUN);
                }
                dp += 1;
                if data[dp - 1] & 0x80 == 0 {
                    break;
                }
            }
        }

        // Extract the length.
        let mut len = usize::from(data[dp]);
        dp += 1;
        if len == ASN1_INDEFINITE_LENGTH {
            if tag & ASN1_CONS_BIT == 0 {
                return Err(INDEFINITE_PRIMITIVE);
            }
            indef_level += 1;
            continue;
        }
        if len > 0x7f {
            let n = len - 0x80;
            if n > size_of::<usize>() - 1 {
                return Err(LENGTH_TOO_LONG);
            }
            if n > data.len() - dp {
                return Err(DATA_OVERRUN);
            }
            len = 0;
            for byte in &data[dp..dp + n] {
                len = len << 8 | usize::from(*byte);
            }
            dp += n;
        }
        if len > data.len() - dp {
            return Err(DATA_OVERRUN);
        }
        dp += len;
    }
}

/// The state that an error message shows.
#[derive(Default)]
struct Cursor {
    /// The position in the machine.
    pc: usize,
    /// The position in the data.
    dp: usize,
    optag: u8,
    tag: u8,
    len: usize,
}

/// Run the machine on the data. `base` is the start of the data as the caller gave
/// it, which may be a null pointer if there is none.
///
/// # Safety
/// The action functions accept `context`, and `actions` has all the actions
/// that the machine names.
unsafe fn decode(
    at: &mut Cursor,
    machine: &[u8],
    actions: *const Action,
    context: *mut c_void,
    base: *const u8,
    data: &[u8],
) -> Result<(), Stop> {
    // SAFETY: Guaranteed by the caller.
    let act = |number: u8, hdr: u8, tag, start: usize, len| unsafe {
        let value = base.wrapping_add(start).cast();
        match (*actions.add(number.into()))(context, hdr.into(), tag, value, len) {
            ret if ret < 0 => Err(Stop::Code(ret)),
            _ => Ok(()),
        }
    };

    // The end of the innermost element.
    let mut datalen = data.len();
    let (mut csp, mut jsp) = (0, 0);
    let mut hdr = 0;
    let mut tdp = 0;
    let mut flags = 0;
    let mut cons_dp_stack = [0u16; NR_CONS_STACK];
    let mut cons_datalen_stack = [0u16; NR_CONS_STACK];
    let mut cons_hdrlen_stack = [0u8; NR_CONS_STACK];
    let mut jump_stack = [0u8; NR_JUMP_STACK];

    loop {
        let pc = at.pc;
        let Some(&op) = machine.get(pc) else {
            return Err(MACHINE_OVERRUN);
        };
        let oplen = op_length(op);
        if oplen == 0 {
            // SAFETY: This only prints.
            unsafe { lupos_asn1_reserved_opcode(op.into(), pc) };
            return Err(Stop::Code(-EBADMSG));
        }
        if oplen > machine.len() - pc {
            return Err(MACHINE_OVERRUN);
        }

        // If this command is meant to match a tag, then do that before
        // evaluating the command.
        if op <= OP_LAST_MATCH {
            // Skip conditional matches if possible.
            if (op & OP_MATCH_COND != 0 && flags & FLAG_MATCHED != 0)
                || (op & OP_MATCH_SKIP != 0 && at.dp == datalen)
            {
                flags &= !FLAG_LAST_MATCHED;
                at.pc += oplen;
                continue;
            }

            flags = 0;
            hdr = 2;

            // Extract a tag from the data.
            if datalen.saturating_sub(at.dp) < 2 {
                return Err(DATA_OVERRUN);
            }
            at.tag = data[at.dp];
            at.dp += 1;
            if at.tag & 0x1f == ASN1_LONG_TAG {
                return Err(Stop::Bad(c"Long tag not supported"));
            }

            if op & OP_MATCH_ANY == 0 {
                // Extract the tag from the machine
                // - Either CONS or PRIM are permitted in the data if
                //   CONS is not set in the op stream, otherwise CONS
                //   is mandatory.
                at.optag = machine[pc + 1];
                flags |= at.optag & FLAG_CONS;

                // Determine whether the tag matched.
                if (at.optag ^ at.tag) & !(at.optag & ASN1_CONS_BIT) != 0 {
                    // All odd-numbered tags are MATCH_OR_SKIP.
                    if op & OP_MATCH_SKIP != 0 {
                        at.pc += oplen;
                        at.dp -= 1;
                        continue;
                    }
                    return Err(UNEXPECTED_TAG);
                }
            }
            flags |= FLAG_MATCHED;

            at.len = data[at.dp].into();
            at.dp += 1;
            if at.len == ASN1_INDEFINITE_LENGTH {
                if at.tag & ASN1_CONS_BIT == 0 {
                    return Err(INDEFINITE_PRIMITIVE);
                }
                flags |= FLAG_INDEFINITE_LENGTH;
                if datalen - at.dp < 2 {
                    return Err(DATA_OVERRUN);
                }
            } else {
                if at.len > 0x7f {
                    let n = at.len - 0x80;
                    if n > 2 {
                        return Err(LENGTH_TOO_LONG);
                    }
                    if n > datalen - at.dp {
                        return Err(DATA_OVERRUN);
                    }
                    hdr += n as u8;
                    at.len = 0;
                    for byte in &data[at.dp..at.dp + n] {
                        at.len = at.len << 8 | usize::from(*byte);
                    }
                    at.dp += n;
                }
                if at.len > datalen - at.dp {
                    return Err(DATA_OVERRUN);
                }
            }

            if flags & FLAG_CONS != 0 {
                // For expected compound forms, we stack the positions
                // of the start and end of the data.
                if csp >= NR_CONS_STACK {
                    return Err(Stop::Bad(c"Cons stack overflow"));
                }
                // The caller limits the data to 65535 bytes.
                cons_dp_stack[csp] = at.dp as u16;
                cons_hdrlen_stack[csp] = hdr;
                if flags & FLAG_INDEFINITE_LENGTH == 0 {
                    cons_datalen_stack[csp] = datalen as u16;
                    datalen = at.dp + at.len;
                } else {
                    cons_datalen_stack[csp] = 0;
                }
                csp += 1;
            }
            tdp = at.dp;
        }

        // Decide how to handle the operation.
        match op {
            0..=OP_LAST_MATCH if op & OP_MATCH_JUMP != 0 => {
                if jsp == NR_JUMP_STACK {
                    return Err(Stop::Bad(c"Jump stack overflow"));
                }
                jump_stack[jsp] = (pc + oplen) as u8;
                jsp += 1;
                at.pc = machine[pc + 2].into();
                continue;
            }

            0..=OP_LAST_MATCH => {
                if flags & (FLAG_CONS | FLAG_INDEFINITE_LENGTH) == FLAG_INDEFINITE_LENGTH {
                    at.len = find_indefinite_length(&data[..datalen], at.dp)?;
                }
                if op & OP_MATCH_ACT != 0 {
                    // The action is the last byte of the operation.
                    act(machine[pc + oplen - 1], hdr, at.tag, at.dp, at.len)?;
                }
                if flags & FLAG_CONS == 0 {
                    at.dp += at.len;
                }
            }

            OP_COND_FAIL => {
                if flags & FLAG_MATCHED == 0 {
                    return Err(UNEXPECTED_TAG);
                }
            }

            OP_COMPLETE => {
                if jsp != 0 || csp != 0 {
                    // SAFETY: This only prints.
                    unsafe { lupos_asn1_stacks_not_empty(jsp as c_uint, csp as c_uint) };
                    return Err(Stop::Code(-EBADMSG));
                }
                return Ok(());
            }

            OP_END_SEQ..=OP_END_SET_OF_ACT => {
                // Only for a SET, not for a SET OF.
                if op & (OP_END_SET | OP_END_OF) == OP_END_SET && flags & FLAG_MATCHED == 0 {
                    return Err(UNEXPECTED_TAG);
                }
                if csp == 0 {
                    return Err(Stop::Bad(c"Cons stack underflow"));
                }
                csp -= 1;
                tdp = cons_dp_stack[csp].into();
                hdr = cons_hdrlen_stack[csp];
                at.len = datalen;
                datalen = cons_datalen_stack[csp].into();
                if datalen == 0 {
                    // Indefinite length - check for the EOC.
                    datalen = at.len;
                    if datalen.saturating_sub(at.dp) < 2 {
                        return Err(DATA_OVERRUN);
                    }
                    at.dp += 1;
                    if data[at.dp - 1] != 0 {
                        if op & OP_END_OF != 0 {
                            at.dp -= 1;
                            csp += 1;
                            at.pc = machine[pc + 1].into();
                            continue;
                        }
                        return Err(MISSING_EOC);
                    }
                    at.dp += 1;
                    if data[at.dp - 1] != 0 {
                        return Err(INVALID_EOC);
                    }
                    at.len = at.dp - tdp - 2;
                } else {
                    if at.dp < at.len && op & OP_END_OF != 0 {
                        datalen = at.len;
                        csp += 1;
                        at.pc = machine[pc + 1].into();
                        continue;
                    }
                    if at.dp != at.len {
                        return Err(Stop::Bad(c"Cons length error"));
                    }
                    at.len -= tdp;
                }

                if op & OP_END_ACT != 0 {
                    act(machine[pc + oplen - 1], hdr, 0, tdp, at.len)?;
                }
            }

            OP_ACT | OP_MAYBE_ACT => {
                if op == OP_ACT || flags & FLAG_LAST_MATCHED != 0 {
                    act(machine[pc + 1], hdr, at.tag, tdp, at.len)?;
                }
            }

            // OP_RETURN; op_length() rejected all others.
            _ => {
                if jsp == 0 {
                    return Err(Stop::Bad(c"Jump stack underflow"));
                }
                jsp -= 1;
                at.pc = jump_stack[jsp].into();
                flags |= FLAG_MATCHED | FLAG_LAST_MATCHED;
                continue;
            }
        }
        at.pc += oplen;
    }
}

/// Decode BER/DER/CER encoded ASN.1 data according to a bytecode pattern
/// produced by asn1_compiler.  Action functions are called on marked tags to
/// allow the caller to retrieve significant data.
///
/// LIMITATIONS:
///
/// To keep down the amount of stack used by this function, the following limits
/// have been imposed:
///
///  (1) This won't handle datalen > 65535 without increasing the size of the
///      cons stack elements and length_too_long checking.
///
///  (2) The stack of constructed types is 10 deep.  If the depth of non-leaf
///      constructed types exceeds this, the decode will fail.
///
///  (3) The SET type (not the SET OF type) isn't really supported as tracking
///      what members of the set have been seen is a pain.
///
/// # Safety
/// `decoder` comes from asn1_compiler, its actions accept `context`, and `data`
/// has `datalen` bytes.
#[no_mangle]
pub unsafe extern "C" fn asn1_ber_decoder(
    decoder: *const Asn1Decoder,
    context: *mut c_void,
    data: *const u8,
    datalen: usize,
) -> c_int {
    if datalen > 65535 {
        return -EMSGSIZE;
    }

    let mut at = Cursor::default();

    // SAFETY: Guaranteed by the caller. Empty data may be a null pointer.
    let result = unsafe {
        let decoder = &*decoder;
        let machine = core::slice::from_raw_parts(decoder.machine, decoder.machlen);
        let octets = if datalen == 0 {
            &[]
        } else {
            core::slice::from_raw_parts(data, datalen)
        };

        decode(&mut at, machine, decoder.actions, context, data, octets)
    };

    match result {
        Ok(()) => 0,
        Err(Stop::Code(code)) => code,
        Err(Stop::Bad(msg)) => {
            // SAFETY: This only prints; msg is a C string.
            unsafe { lupos_asn1_debug(msg.as_ptr(), at.pc, at.dp, at.optag, at.tag, at.len) };
            -EBADMSG
        }
    }
}
