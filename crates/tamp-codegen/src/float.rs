//! Shortest round-trip float digits for the native runtime.
//!
//! The algorithm is Ryu (Ulf Adams, "Ryū: fast float-to-string
//! conversion", PLDI 2018), in the form of the reference implementation's
//! `d2d` with its general digit-removal loop, except that an exact tie
//! between two shortest candidates goes to the larger one. `f32` values go through the
//! same core with their own mantissa and exponent: the core needs only the
//! binary significand, exponent and boundary flags, and the `f64` tables
//! cover the smaller `f32` range.
//!
//! [`shortest`] is a plain Rust model of exactly what the generated code
//! computes (`runtime.rs`, `define_print_float`); the tests check it
//! against Rust's own shortest formatting, which the interpreter uses.

use crate::emit;
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{
    GlobalValue, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, Value, types,
};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::{DataId, FuncId, Module as _};
use cranelift_object::ObjectModule;
use std::sync::OnceLock;

/// Bits kept of `5^i` and of `2^k / 5^i` in the tables.
pub(crate) const POW5_BITCOUNT: i64 = 125;
pub(crate) const POW5_INV_BITCOUNT: i64 = 125;
pub(crate) const POW5_TABLE_SIZE: usize = 326;
pub(crate) const POW5_INV_TABLE_SIZE: usize = 342;

pub(crate) struct Tables {
    /// `5^i`, scaled to exactly `POW5_BITCOUNT` bits.
    pub pow5: Vec<u128>,
    /// `floor(2^(bitlen(5^i) - 1 + POW5_INV_BITCOUNT) / 5^i) + 1`.
    pub pow5_inv: Vec<u128>,
}

pub(crate) fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut pow5 = Vec::new();
        let mut pow5_inv = Vec::new();
        let mut p = Big::one();
        for i in 0..POW5_TABLE_SIZE.max(POW5_INV_TABLE_SIZE) {
            let len = p.bits() as i64;
            if i < POW5_TABLE_SIZE {
                pow5.push(p.shifted_to_u128(len - POW5_BITCOUNT));
            }
            if i < POW5_INV_TABLE_SIZE {
                let j = len - 1 + POW5_INV_BITCOUNT;
                pow5_inv.push(Big::pow2_div(j as u32, &p) + 1);
            }
            p.mul_small(5);
        }
        Tables { pow5, pow5_inv }
    })
}

/// Minimal unsigned big integer for building the tables (little-endian
/// 32-bit limbs).
#[derive(Clone)]
struct Big(Vec<u32>);

impl Big {
    fn one() -> Big {
        Big(vec![1])
    }

    fn mul_small(&mut self, m: u32) {
        let mut carry = 0u64;
        for limb in &mut self.0 {
            let v = u64::from(*limb) * u64::from(m) + carry;
            *limb = v as u32;
            carry = v >> 32;
        }
        if carry > 0 {
            self.0.push(carry as u32);
        }
    }

    fn bits(&self) -> u32 {
        let top = *self.0.last().expect("nonempty");
        32 * (self.0.len() as u32 - 1) + (32 - top.leading_zeros())
    }

    fn bit(&self, i: u32) -> bool {
        let limb = (i / 32) as usize;
        limb < self.0.len() && (self.0[limb] >> (i % 32)) & 1 == 1
    }

    /// `self >> shift` (or `<<` for negative `shift`), which must fit in
    /// 128 bits.
    fn shifted_to_u128(&self, shift: i64) -> u128 {
        let mut r = 0u128;
        for out in 0..128i64 {
            let src = out + shift;
            if src >= 0 && self.bit(src as u32) {
                r |= 1 << out;
            }
        }
        debug_assert!(self.bits() as i64 - shift <= 128);
        r
    }

    fn ge(&self, other: &Big) -> bool {
        let n = self.0.len().max(other.0.len());
        for i in (0..n).rev() {
            let (a, b) = (
                self.0.get(i).copied().unwrap_or(0),
                other.0.get(i).copied().unwrap_or(0),
            );
            if a != b {
                return a > b;
            }
        }
        true
    }

    fn sub(&mut self, other: &Big) {
        let mut borrow = 0i64;
        for i in 0..self.0.len() {
            let v = i64::from(self.0[i]) - i64::from(other.0.get(i).copied().unwrap_or(0)) - borrow;
            self.0[i] = v.rem_euclid(1 << 32) as u32;
            borrow = i64::from(v < 0);
        }
        debug_assert_eq!(borrow, 0);
    }

    fn shl1_plus(&mut self, bit: bool) {
        let mut carry = u32::from(bit);
        for limb in &mut self.0 {
            let next = *limb >> 31;
            *limb = (*limb << 1) | carry;
            carry = next;
        }
        if carry > 0 {
            self.0.push(carry);
        }
    }

    /// `floor(2^j / d)`, which must fit in 128 bits.
    fn pow2_div(j: u32, d: &Big) -> u128 {
        let mut r = Big(vec![0]);
        let mut q = 0u128;
        for b in (0..=j).rev() {
            r.shl1_plus(b == j);
            if r.ge(d) {
                r.sub(d);
                assert!(b < 128, "quotient exceeds 128 bits");
                q |= 1 << b;
            }
        }
        q
    }
}

#[cfg(test)]
fn pow5bits(e: i64) -> i64 {
    ((e * 1_217_359) >> 19) + 1
}

#[cfg(test)]
fn log10_pow2(e: i64) -> i64 {
    (e * 78_913) >> 18
}

#[cfg(test)]
fn log10_pow5(e: i64) -> i64 {
    (e * 732_923) >> 20
}

/// Binary decomposition of a finite, nonzero float: the value is
/// `m2 × 2^e2 / 4` (Ryu's convention, two extra bits for the interval
/// bounds) and `mm_shift` says whether the lower neighbour is a full step
/// away (false only at the bottom of a binade).
#[cfg(test)]
fn decode(bits: u64, mantissa_bits: u32, exponent_bits: u32) -> (u64, i64, bool) {
    let bias = (1i64 << (exponent_bits - 1)) - 1;
    let mantissa = bits & ((1 << mantissa_bits) - 1);
    let exponent = ((bits >> mantissa_bits) & ((1 << exponent_bits) - 1)) as i64;
    let (m2, e2) = if exponent == 0 {
        (mantissa, 1 - bias - i64::from(mantissa_bits) - 2)
    } else {
        (
            (1 << mantissa_bits) | mantissa,
            exponent - bias - i64::from(mantissa_bits) - 2,
        )
    };
    (m2, e2, mantissa != 0 || exponent <= 1)
}

#[cfg(test)]
fn mul_shift(m: u64, mul: u128, j: i64) -> u64 {
    let lo = u128::from(m) * (mul as u64 as u128);
    let hi = u128::from(m) * (mul >> 64);
    (((lo >> 64) + hi) >> (j - 64)) as u64
}

#[cfg(test)]
fn pow5_factor(mut v: u64) -> i64 {
    let mut n = 0;
    while v.is_multiple_of(5) {
        v /= 5;
        n += 1;
    }
    n
}

/// Shortest decimal digits and decimal exponent (`digits × 10^exp`, no
/// trailing zeros in `digits`) of `m2 × 2^e2 / 4`, `m2 > 0`.
#[cfg(test)]
pub(crate) fn shortest(m2: u64, e2: i64, mm_shift: bool) -> (u64, i64) {
    let t = tables();
    let accept_bounds = m2.is_multiple_of(2);
    let mv = 4 * m2;
    let mm_shift = u64::from(mm_shift);
    let (mut vr, mut vp, mut vm, e10);
    let mut vm_tz = false;
    if e2 >= 0 {
        let q = log10_pow2(e2) - i64::from(e2 > 3);
        e10 = q;
        let k = POW5_INV_BITCOUNT + pow5bits(q) - 1;
        let i = -e2 + q + k;
        let mul = t.pow5_inv[q as usize];
        vr = mul_shift(4 * m2, mul, i);
        vp = mul_shift(4 * m2 + 2, mul, i);
        vm = mul_shift(4 * m2 - 1 - mm_shift, mul, i);
        if q <= 21 && !mv.is_multiple_of(5) {
            if accept_bounds {
                vm_tz = pow5_factor(mv - 1 - mm_shift) >= q;
            } else {
                vp -= u64::from(pow5_factor(mv + 2) >= q);
            }
        }
    } else {
        let q = log10_pow5(-e2) - i64::from(-e2 > 1);
        e10 = q + e2;
        let i = -e2 - q;
        let k = pow5bits(i) - POW5_BITCOUNT;
        let j = q - k;
        let mul = t.pow5[i as usize];
        vr = mul_shift(4 * m2, mul, j);
        vp = mul_shift(4 * m2 + 2, mul, j);
        vm = mul_shift(4 * m2 - 1 - mm_shift, mul, j);
        if q <= 1 {
            if accept_bounds {
                vm_tz = mm_shift == 1;
            } else {
                vp -= 1;
            }
        }
    }
    let mut removed = 0;
    let mut last = 0;
    while vp / 10 > vm / 10 {
        vm_tz &= vm.is_multiple_of(10);
        last = vr % 10;
        vr /= 10;
        vp /= 10;
        vm /= 10;
        removed += 1;
    }
    if vm_tz {
        while vm.is_multiple_of(10) {
            last = vr % 10;
            vr /= 10;
            vm /= 10;
            removed += 1;
        }
    }
    // Reference Ryu tracks whether the digits removed after `last` were all
    // zero (`vrIsTrailingZeros`) to round an exact tie to even. Tamp's
    // format takes the larger candidate on a tie (SPECIFICATION.md §5.6),
    // so a removed digit of 5 always rounds up and that flag is not needed.
    let mut out = vr + u64::from((vr == vm && (!accept_bounds || !vm_tz)) || last >= 5);
    let mut exp = e10 + removed;
    while out.is_multiple_of(10) {
        out /= 10;
        exp += 1;
    }
    (out, exp)
}

#[cfg(not(target_endian = "little"))]
compile_error!("the float tables are emitted little-endian for the host target");

/// Table contents as stored in the object: each entry is the low then the
/// high 64 bits, little-endian.
pub(crate) fn table_bytes(entries: &[u128]) -> Vec<u8> {
    entries.iter().flat_map(|e| e.to_le_bytes()).collect()
}

/// Symbols the generated float printer uses.
pub(crate) struct FloatRuntime {
    pub print_float: FuncId,
    pub pow5_factor: FuncId,
    pub write_all: FuncId,
    pub pow5: DataId,
    pub pow5_inv: DataId,
}

// Small structured-control-flow helpers over `FunctionBuilder`. State that
// crosses blocks lives in `Variable`s.

fn if_then(b: &mut FunctionBuilder, cond: Value, then: impl FnOnce(&mut FunctionBuilder)) {
    let (t, done) = (b.create_block(), b.create_block());
    b.ins().brif(cond, t, &[], done, &[]);
    b.switch_to_block(t);
    then(b);
    b.ins().jump(done, &[]);
    b.switch_to_block(done);
}

fn if_else(
    b: &mut FunctionBuilder,
    cond: Value,
    then: impl FnOnce(&mut FunctionBuilder),
    otherwise: impl FnOnce(&mut FunctionBuilder),
) {
    let (t, e, done) = (b.create_block(), b.create_block(), b.create_block());
    b.ins().brif(cond, t, &[], e, &[]);
    b.switch_to_block(t);
    then(b);
    b.ins().jump(done, &[]);
    b.switch_to_block(e);
    otherwise(b);
    b.ins().jump(done, &[]);
    b.switch_to_block(done);
}

fn while_loop(
    b: &mut FunctionBuilder,
    mut cond: impl FnMut(&mut FunctionBuilder) -> Value,
    body: impl FnOnce(&mut FunctionBuilder),
) {
    let (head, inner, done) = (b.create_block(), b.create_block(), b.create_block());
    b.ins().jump(head, &[]);
    b.switch_to_block(head);
    let c = cond(b);
    b.ins().brif(c, inner, &[], done, &[]);
    b.switch_to_block(inner);
    body(b);
    b.ins().jump(head, &[]);
    b.switch_to_block(done);
}

fn var(b: &mut FunctionBuilder, init: Value) -> Variable {
    let v = b.declare_var(types::I64);
    b.def_var(v, init);
    v
}

fn konst(b: &mut FunctionBuilder, v: i64) -> Value {
    b.ins().iconst(types::I64, v)
}

/// Comparison result widened to an `i64` 0 or 1.
fn flag(b: &mut FunctionBuilder, cc: IntCC, x: Value, y: Value) -> Value {
    let c = b.ins().icmp(cc, x, y);
    b.ins().uextend(types::I64, c)
}

fn flag_imm(b: &mut FunctionBuilder, cc: IntCC, x: Value, y: i64) -> Value {
    let c = b.ins().icmp_imm_s(cc, x, y);
    b.ins().uextend(types::I64, c)
}

/// `pow5_factor(v)`: how many times 5 divides `v` (`v > 0`).
pub(crate) fn define_pow5_factor(b: &mut FunctionBuilder) {
    let entry = b.current_block().expect("in entry");
    let v0 = b.block_params(entry)[0];
    let v = var(b, v0);
    let zero = konst(b, 0);
    let n = var(b, zero);
    while_loop(
        b,
        |b| {
            let x = b.use_var(v);
            let r = b.ins().urem_imm_u(x, 5);
            b.ins().icmp_imm_s(IntCC::Equal, r, 0)
        },
        |b| {
            let x = b.use_var(v);
            let x = b.ins().udiv_imm_u(x, 5);
            b.def_var(v, x);
            let c = b.use_var(n);
            let c = b.ins().iadd_imm_s(c, 1);
            b.def_var(n, c);
        },
    );
    let r = b.use_var(n);
    b.ins().return_(&[r]);
}

/// `print_float(bits, is_f64)`: writes the float whose IEEE bits are `bits`
/// (an `f32`'s in the low 32 bits when `is_f64` is 0) in the format of
/// SPECIFICATION.md §5.6, then `\n`, with one write. The digit computation
/// mirrors [`shortest`] step for step.
pub(crate) fn define_print_float(obj: &mut ObjectModule, b: &mut FunctionBuilder, rt: &FloatRuntime) {
    let ptr_ty = obj.target_config().pointer_type();
    let entry = b.current_block().expect("in entry");
    let params = b.block_params(entry).to_vec();
    let (bits, is_f64) = (params[0], params[1]);
    let is_f64 = b.ins().icmp_imm_s(IntCC::NotEqual, is_f64, 0);
    let pick = |b: &mut FunctionBuilder, if64: i64, if32: i64| {
        let x = konst(b, if64);
        let y = konst(b, if32);
        b.ins().select(is_f64, x, y)
    };
    let mbits = pick(b, 52, 23);
    let emask = pick(b, 0x7ff, 0xff);
    let bias = pick(b, 1023, 127);
    let sign_shift = pick(b, 63, 31);
    let one = konst(b, 1);
    let sign = b.ins().ushr(bits, sign_shift);
    let negative = b.ins().band_imm_u(sign, 1);
    let lead = b.ins().ishl(one, mbits);
    let mmask = b.ins().isub(lead, one);
    let mantissa = b.ins().band(bits, mmask);
    let shifted = b.ins().ushr(bits, mbits);
    let exponent = b.ins().band(shifted, emask);

    const OUT: u32 = 48;
    const DIGITS: u32 = 24;
    let out_slot = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, OUT, 0));
    let dig_slot = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, DIGITS, 0));
    let out = b.ins().stack_addr(ptr_ty, out_slot, 0);
    let dig = b.ins().stack_addr(ptr_ty, dig_slot, 0);
    let zero = konst(b, 0);
    let pos = var(b, zero);

    // Appends one byte (an `i64` holding the character) to the output.
    let put = |b: &mut FunctionBuilder, ch: Value| {
        let p = b.use_var(pos);
        let off = emit::to_ptr(b, ptr_ty, p);
        let addr = b.ins().iadd(out, off);
        let byte = b.ins().ireduce(types::I8, ch);
        b.ins().store(MemFlagsData::trusted(), byte, addr, 0);
        let p = b.ins().iadd_imm_s(p, 1);
        b.def_var(pos, p);
    };
    let put_c = |b: &mut FunctionBuilder, ch: u8| {
        let c = konst(b, i64::from(ch));
        put(b, c);
    };
    let put_str = |b: &mut FunctionBuilder, s: &str| {
        for ch in s.bytes() {
            put_c(b, ch);
        }
    };
    let put_sign = |b: &mut FunctionBuilder| {
        let neg = b.ins().icmp_imm_s(IntCC::NotEqual, negative, 0);
        if_then(b, neg, |b| put_c(b, b'-'));
    };
    let dig_at = |b: &mut FunctionBuilder, k: Value| {
        let off = emit::to_ptr(b, ptr_ty, k);
        let addr = b.ins().iadd(dig, off);
        let byte = b.ins().load(types::I8, MemFlagsData::trusted(), addr, 0);
        b.ins().uextend(types::I64, byte)
    };

    let special = b.ins().icmp(IntCC::Equal, exponent, emask);
    if_else(
        b,
        special,
        |b| {
            let nan = b.ins().icmp_imm_s(IntCC::NotEqual, mantissa, 0);
            if_else(
                b,
                nan,
                |b| put_str(b, "nan"),
                |b| {
                    put_sign(b);
                    put_str(b, "inf");
                },
            );
        },
        |b| {
            put_sign(b);
            let output = var(b, zero);
            let exp10 = var(b, zero);
            let both = b.ins().bor(exponent, mantissa);
            let is_zero = b.ins().icmp_imm_s(IntCC::Equal, both, 0);
            if_else(
                b,
                is_zero,
                |_| {},
                |b| {
                    let (d, e) = shortest_ir(b, obj, rt, exponent, mantissa, mbits, bias);
                    b.def_var(output, d);
                    b.def_var(exp10, e);
                },
            );
            layout_ir(b, output, exp10, dig, ptr_ty, &put, &put_c, &dig_at);
        },
    );
    put_c(b, b'\n');
    let fd = b.ins().iconst(types::I32, 1);
    let len = b.use_var(pos);
    let wf = obj.declare_func_in_func(rt.write_all, b.func);
    b.ins().call(wf, &[fd, out, len]);
    b.ins().return_(&[]);
}

/// Loads entry `idx` (low, high) of a 128-bit table.
fn table_entry(b: &mut FunctionBuilder, ptr_ty: types::Type, g: GlobalValue, idx: Value) -> (Value, Value) {
    let base = b.ins().symbol_value(ptr_ty, g);
    let off = b.ins().imul_imm_s(idx, 16);
    let off = emit::to_ptr(b, ptr_ty, off);
    let addr = b.ins().iadd(base, off);
    let flags = MemFlagsData::trusted().with_readonly(true);
    let lo = b.ins().load(types::I64, flags, addr, 0);
    let hi = b.ins().load(types::I64, flags, addr, 8);
    (lo, hi)
}

/// `mul_shift` of the model: `((m × lo) >> 64) + m × hi`, shifted right by
/// `j - 64`, in 128-bit arithmetic.
fn mul_shift_ir(b: &mut FunctionBuilder, m: Value, lo: Value, hi: Value, j: Value) -> Value {
    let m = b.ins().uextend(types::I128, m);
    let lo = b.ins().uextend(types::I128, lo);
    let hi = b.ins().uextend(types::I128, hi);
    let b0 = b.ins().imul(m, lo);
    let b0 = b.ins().ushr_imm_u(b0, 64);
    let b2 = b.ins().imul(m, hi);
    let sum = b.ins().iadd(b0, b2);
    let sh = b.ins().iadd_imm_s(j, -64);
    let r = b.ins().ushr(sum, sh);
    b.ins().ireduce(types::I64, r)
}

fn pow5bits_ir(b: &mut FunctionBuilder, e: Value) -> Value {
    let x = b.ins().imul_imm_s(e, 1_217_359);
    let x = b.ins().sshr_imm_u(x, 19);
    b.ins().iadd_imm_s(x, 1)
}

/// [`shortest`] for a finite nonzero float, without the final stripping of
/// trailing zeros. Returns the digits and their decimal exponent.
fn shortest_ir(
    b: &mut FunctionBuilder,
    obj: &mut ObjectModule,
    rt: &FloatRuntime,
    exponent: Value,
    mantissa: Value,
    mbits: Value,
    bias: Value,
) -> (Value, Value) {
    let ptr_ty = obj.target_config().pointer_type();
    let g_pow5 = obj.declare_data_in_func(rt.pow5, b.func);
    let g_pow5_inv = obj.declare_data_in_func(rt.pow5_inv, b.func);
    let f_pow5_factor = obj.declare_func_in_func(rt.pow5_factor, b.func);
    let one = konst(b, 1);
    let zero = konst(b, 0);
    let subnormal = b.ins().icmp_imm_s(IntCC::Equal, exponent, 0);
    let lead = b.ins().ishl(one, mbits);
    let normal_m2 = b.ins().bor(mantissa, lead);
    let m2 = b.ins().select(subnormal, mantissa, normal_m2);
    let base_e = b.ins().select(subnormal, one, exponent);
    let e2 = b.ins().isub(base_e, bias);
    let e2 = b.ins().isub(e2, mbits);
    let e2 = b.ins().iadd_imm_s(e2, -2);
    let m_nonzero = flag_imm(b, IntCC::NotEqual, mantissa, 0);
    let e_low = flag_imm(b, IntCC::SignedLessThanOrEqual, exponent, 1);
    let mm_shift = b.ins().bor(m_nonzero, e_low);
    let low_bit = b.ins().band_imm_u(m2, 1);
    let accept = flag_imm(b, IntCC::Equal, low_bit, 0);
    let mv = b.ins().ishl_imm_u(m2, 2);
    let mv_p = b.ins().iadd_imm_s(mv, 2);
    let mv_m = b.ins().isub(mv, one);
    let mv_m = b.ins().isub(mv_m, mm_shift);

    let vr = var(b, zero);
    let vp = var(b, zero);
    let vm = var(b, zero);
    let e10 = var(b, zero);
    let vm_tz = var(b, zero);
    let pow5_factor_ge = |b: &mut FunctionBuilder, v: Value, q: Value| {
        let call = b.ins().call(f_pow5_factor, &[v]);
        let n = b.inst_results(call)[0];
        flag(b, IntCC::SignedGreaterThanOrEqual, n, q)
    };
    let mul_all = |b: &mut FunctionBuilder, lo: Value, hi: Value, j: Value| {
        let r = mul_shift_ir(b, mv, lo, hi, j);
        let p = mul_shift_ir(b, mv_p, lo, hi, j);
        let m = mul_shift_ir(b, mv_m, lo, hi, j);
        b.def_var(vr, r);
        b.def_var(vp, p);
        b.def_var(vm, m);
    };

    let nonneg = b.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, e2, 0);
    if_else(
        b,
        nonneg,
        |b| {
            let x = b.ins().imul_imm_s(e2, 78_913);
            let x = b.ins().sshr_imm_u(x, 18);
            let gt3 = flag_imm(b, IntCC::SignedGreaterThan, e2, 3);
            let q = b.ins().isub(x, gt3);
            b.def_var(e10, q);
            let p5 = pow5bits_ir(b, q);
            let k = b.ins().iadd_imm_s(p5, POW5_INV_BITCOUNT - 1);
            let i = b.ins().isub(q, e2);
            let i = b.ins().iadd(i, k);
            let (lo, hi) = table_entry(b, ptr_ty, g_pow5_inv, q);
            mul_all(b, lo, hi, i);
            let small_q = b.ins().icmp_imm_s(IntCC::SignedLessThanOrEqual, q, 21);
            let r5 = b.ins().urem_imm_u(mv, 5);
            let not5 = b.ins().icmp_imm_s(IntCC::NotEqual, r5, 0);
            let check = b.ins().band(small_q, not5);
            if_then(b, check, |b| {
                let acc = b.ins().icmp_imm_s(IntCC::NotEqual, accept, 0);
                if_else(
                    b,
                    acc,
                    |b| {
                        let t = pow5_factor_ge(b, mv_m, q);
                        b.def_var(vm_tz, t);
                    },
                    |b| {
                        let t = pow5_factor_ge(b, mv_p, q);
                        let p = b.use_var(vp);
                        let p = b.ins().isub(p, t);
                        b.def_var(vp, p);
                    },
                );
            });
        },
        |b| {
            let ne2 = b.ins().ineg(e2);
            let x = b.ins().imul_imm_s(ne2, 732_923);
            let x = b.ins().sshr_imm_u(x, 20);
            let gt1 = flag_imm(b, IntCC::SignedGreaterThan, ne2, 1);
            let q = b.ins().isub(x, gt1);
            let e = b.ins().iadd(q, e2);
            b.def_var(e10, e);
            let i = b.ins().isub(ne2, q);
            let p5 = pow5bits_ir(b, i);
            let k = b.ins().iadd_imm_s(p5, -POW5_BITCOUNT);
            let j = b.ins().isub(q, k);
            let (lo, hi) = table_entry(b, ptr_ty, g_pow5, i);
            mul_all(b, lo, hi, j);
            let q_le1 = b.ins().icmp_imm_s(IntCC::SignedLessThanOrEqual, q, 1);
            if_then(b, q_le1, |b| {
                let acc = b.ins().icmp_imm_s(IntCC::NotEqual, accept, 0);
                if_else(
                    b,
                    acc,
                    |b| b.def_var(vm_tz, mm_shift),
                    |b| {
                        let p = b.use_var(vp);
                        let p = b.ins().iadd_imm_s(p, -1);
                        b.def_var(vp, p);
                    },
                );
            });
        },
    );

    // Digit removal (the model's general loop).
    let removed = var(b, zero);
    let last = var(b, zero);
    let step = |b: &mut FunctionBuilder| {
        let r = b.use_var(vr);
        let d = b.ins().urem_imm_u(r, 10);
        b.def_var(last, d);
        for v in [vr, vp, vm] {
            let x = b.use_var(v);
            let x = b.ins().udiv_imm_u(x, 10);
            b.def_var(v, x);
        }
        let n = b.use_var(removed);
        let n = b.ins().iadd_imm_s(n, 1);
        b.def_var(removed, n);
    };
    while_loop(
        b,
        |b| {
            let p = b.use_var(vp);
            let m = b.use_var(vm);
            let p = b.ins().udiv_imm_u(p, 10);
            let m = b.ins().udiv_imm_u(m, 10);
            b.ins().icmp(IntCC::UnsignedGreaterThan, p, m)
        },
        |b| {
            let m = b.use_var(vm);
            let r = b.ins().urem_imm_u(m, 10);
            let z = flag_imm(b, IntCC::Equal, r, 0);
            let t = b.use_var(vm_tz);
            let t = b.ins().band(t, z);
            b.def_var(vm_tz, t);
            step(b);
        },
    );
    let vmt = b.use_var(vm_tz);
    let vmt = b.ins().icmp_imm_s(IntCC::NotEqual, vmt, 0);
    if_then(b, vmt, |b| {
        while_loop(
            b,
            |b| {
                let m = b.use_var(vm);
                let r = b.ins().urem_imm_u(m, 10);
                b.ins().icmp_imm_s(IntCC::Equal, r, 0)
            },
            step,
        );
    });
    // Round: a removed digit of 5 or more rounds up, ties included, as in
    // the model.
    let r = b.use_var(vr);
    let m = b.use_var(vm);
    let at_vm = flag(b, IntCC::Equal, r, m);
    let vmt = b.use_var(vm_tz);
    let not_acc = b.ins().bxor_imm_u(accept, 1);
    let not_vmt = b.ins().bxor_imm_u(vmt, 1);
    let either = b.ins().bor(not_acc, not_vmt);
    let low = b.ins().band(at_vm, either);
    let l = b.use_var(last);
    let ge5 = flag_imm(b, IntCC::UnsignedGreaterThanOrEqual, l, 5);
    let up = b.ins().bor(low, ge5);
    let output = b.ins().iadd(r, up);
    let e = b.use_var(e10);
    let n = b.use_var(removed);
    let exp = b.ins().iadd(e, n);
    (output, exp)
}

/// Strips trailing zeros from `output`, writes its digits to `dig`, and
/// appends the layout of SPECIFICATION.md §5.6 (as `tamp_ir::float::layout`).
#[allow(clippy::too_many_arguments)]
fn layout_ir(
    b: &mut FunctionBuilder,
    output: Variable,
    exp10: Variable,
    dig: Value,
    ptr_ty: types::Type,
    put: &dyn Fn(&mut FunctionBuilder, Value),
    put_c: &dyn Fn(&mut FunctionBuilder, u8),
    dig_at: &dyn Fn(&mut FunctionBuilder, Value) -> Value,
) {
    // Strip trailing zeros (none for zero itself).
    while_loop(
        b,
        |b| {
            let o = b.use_var(output);
            let nz = flag_imm(b, IntCC::NotEqual, o, 0);
            let r = b.ins().urem_imm_u(o, 10);
            let z = flag_imm(b, IntCC::Equal, r, 0);
            let both = b.ins().band(nz, z);
            b.ins().icmp_imm_s(IntCC::NotEqual, both, 0)
        },
        |b| {
            let o = b.use_var(output);
            let o = b.ins().udiv_imm_u(o, 10);
            b.def_var(output, o);
            let e = b.use_var(exp10);
            let e = b.ins().iadd_imm_s(e, 1);
            b.def_var(exp10, e);
        },
    );
    // Digit count (at least 1).
    let o = b.use_var(output);
    let one = konst(b, 1);
    let n = var(b, one);
    let t0 = b.ins().udiv_imm_u(o, 10);
    let t = var(b, t0);
    while_loop(
        b,
        |b| {
            let x = b.use_var(t);
            b.ins().icmp_imm_s(IntCC::NotEqual, x, 0)
        },
        |b| {
            let x = b.use_var(t);
            let x = b.ins().udiv_imm_u(x, 10);
            b.def_var(t, x);
            let c = b.use_var(n);
            let c = b.ins().iadd_imm_s(c, 1);
            b.def_var(n, c);
        },
    );
    // Digits, most significant first, as ASCII.
    let n_v = b.use_var(n);
    let k = var(b, n_v);
    b.def_var(t, o);
    while_loop(
        b,
        |b| {
            let x = b.use_var(k);
            b.ins().icmp_imm_s(IntCC::SignedGreaterThan, x, 0)
        },
        |b| {
            let kv = b.use_var(k);
            let kv = b.ins().iadd_imm_s(kv, -1);
            b.def_var(k, kv);
            let x = b.use_var(t);
            let d = b.ins().urem_imm_u(x, 10);
            let ch = b.ins().iadd_imm_s(d, i64::from(b'0'));
            let ch = b.ins().ireduce(types::I8, ch);
            let off = emit::to_ptr(b, ptr_ty, kv);
            let addr = b.ins().iadd(dig, off);
            b.ins().store(MemFlagsData::trusted(), ch, addr, 0);
            let x = b.ins().udiv_imm_u(x, 10);
            b.def_var(t, x);
        },
    );
    // Copies digits [from, to).
    let copy = |b: &mut FunctionBuilder, from: Value, to: Value| {
        let i = var(b, from);
        while_loop(
            b,
            |b| {
                let x = b.use_var(i);
                b.ins().icmp(IntCC::SignedLessThan, x, to)
            },
            |b| {
                let x = b.use_var(i);
                let ch = dig_at(b, x);
                put(b, ch);
                let x = b.ins().iadd_imm_s(x, 1);
                b.def_var(i, x);
            },
        );
    };
    let ev = b.use_var(exp10);
    let nm1 = b.ins().iadd_imm_s(n_v, -1);
    let e = b.ins().iadd(ev, nm1);
    let ge = flag_imm(b, IntCC::SignedGreaterThanOrEqual, e, -4);
    let le = flag_imm(b, IntCC::SignedLessThanOrEqual, e, 15);
    let positional = b.ins().band(ge, le);
    let positional = b.ins().icmp_imm_s(IntCC::NotEqual, positional, 0);
    if_else(
        b,
        positional,
        |b| {
            let nonneg = b.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, e, 0);
            if_else(
                b,
                nonneg,
                |b| {
                    let int_len = b.ins().iadd_imm_s(e, 1);
                    let zero = konst(b, 0);
                    let i = var(b, zero);
                    while_loop(
                        b,
                        |b| {
                            let x = b.use_var(i);
                            b.ins().icmp(IntCC::SignedLessThan, x, int_len)
                        },
                        |b| {
                            let x = b.use_var(i);
                            let have = b.ins().icmp(IntCC::SignedLessThan, x, n_v);
                            // Index 0 when past the digits: always in bounds.
                            let zero = konst(b, 0);
                            let idx = b.ins().select(have, x, zero);
                            let d = dig_at(b, idx);
                            let z = konst(b, i64::from(b'0'));
                            let ch = b.ins().select(have, d, z);
                            put(b, ch);
                            let x = b.ins().iadd_imm_s(x, 1);
                            b.def_var(i, x);
                        },
                    );
                    put_c(b, b'.');
                    let frac = b.ins().icmp(IntCC::SignedGreaterThan, n_v, int_len);
                    if_else(b, frac, |b| copy(b, int_len, n_v), |b| put_c(b, b'0'));
                },
                |b| {
                    put_c(b, b'0');
                    put_c(b, b'.');
                    let zs = b.ins().ineg(e);
                    let zs = b.ins().iadd_imm_s(zs, -1);
                    let z = var(b, zs);
                    while_loop(
                        b,
                        |b| {
                            let x = b.use_var(z);
                            b.ins().icmp_imm_s(IntCC::SignedGreaterThan, x, 0)
                        },
                        |b| {
                            put_c(b, b'0');
                            let x = b.use_var(z);
                            let x = b.ins().iadd_imm_s(x, -1);
                            b.def_var(z, x);
                        },
                    );
                    let zero = konst(b, 0);
                    copy(b, zero, n_v);
                },
            );
        },
        |b| {
            let zero = konst(b, 0);
            let first = dig_at(b, zero);
            put(b, first);
            put_c(b, b'.');
            let more = b.ins().icmp_imm_s(IntCC::SignedGreaterThan, n_v, 1);
            if_else(
                b,
                more,
                |b| {
                    let one = konst(b, 1);
                    copy(b, one, n_v);
                },
                |b| put_c(b, b'0'),
            );
            put_c(b, b'e');
            let neg = b.ins().icmp_imm_s(IntCC::SignedLessThan, e, 0);
            if_then(b, neg, |b| put_c(b, b'-'));
            let ne = b.ins().ineg(e);
            let a = b.ins().select(neg, ne, e);
            let ge100 = b.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, a, 100);
            if_then(b, ge100, |b| {
                let h = b.ins().udiv_imm_u(a, 100);
                let ch = b.ins().iadd_imm_s(h, i64::from(b'0'));
                put(b, ch);
            });
            let ge10 = b.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, a, 10);
            if_then(b, ge10, |b| {
                let t = b.ins().udiv_imm_u(a, 10);
                let t = b.ins().urem_imm_u(t, 10);
                let ch = b.ins().iadd_imm_s(t, i64::from(b'0'));
                put(b, ch);
            });
            let u = b.ins().urem_imm_u(a, 10);
            let ch = b.ins().iadd_imm_s(u, i64::from(b'0'));
            put(b, ch);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Digits and first-digit exponent as Rust's `{:e}` gives them.
    fn rust(s: String) -> (u64, i64) {
        let (digits, exp) = tamp_ir::float::split_scientific(&s);
        (digits.parse().unwrap(), i64::from(exp))
    }

    fn model_f64(x: f64) -> (u64, i64) {
        let (m2, e2, mm) = decode(x.to_bits(), 52, 11);
        let (d, e) = shortest(m2, e2, mm);
        (d, e + d.ilog10() as i64)
    }

    fn model_f32(x: f32) -> (u64, i64) {
        let (m2, e2, mm) = decode(u64::from(x.to_bits()), 23, 8);
        let (d, e) = shortest(m2, e2, mm);
        (d, e + d.ilog10() as i64)
    }

    fn xorshift(x: &mut u64) -> u64 {
        *x ^= *x << 13;
        *x ^= *x >> 7;
        *x ^= *x << 17;
        *x
    }

    #[test]
    fn table_edges() {
        let t = tables();
        assert_eq!(t.pow5[0], 1 << 124);
        assert_eq!(t.pow5_inv[0], (1 << 125) + 1);
        assert_eq!(t.pow5[1], 5 << 122);
        // 2^127 / 5 = 0x1999…9.99…, so floor + 1 ends in A.
        assert_eq!(t.pow5_inv[1], 0x1999_9999_9999_9999_9999_9999_9999_999a);
        for (i, (p, inv)) in t.pow5.iter().zip(&t.pow5_inv).enumerate() {
            assert_eq!(128 - p.leading_zeros(), 125, "pow5[{i}] has 125 bits");
            assert!(128 - inv.leading_zeros() <= 126, "pow5_inv[{i}] fits");
        }
    }

    #[test]
    fn f64_special_values() {
        let mut xs = vec![
            f64::MIN_POSITIVE,
            f64::MAX,
            5e-324,
            1e-323,
            2.225073858507201e-308,
            1.0,
            0.1,
            0.3,
            1e22,
            1e23,
            9007199254740993.0,
            2.0f64.powi(-1074),
        ];
        for e in -1074..=1023 {
            xs.push(2.0f64.powi(e));
        }
        for e in -323..=308 {
            if let Ok(v) = format!("1e{e}").parse::<f64>() {
                xs.extend([
                    v,
                    f64::from_bits(v.to_bits() + 1),
                    f64::from_bits(v.to_bits() - 1),
                ]);
            }
        }
        for x in xs {
            if x > 0.0 && x.is_finite() {
                assert_eq!(
                    model_f64(x),
                    rust(format!("{x:e}")),
                    "{x:e} bits {:#x}",
                    x.to_bits()
                );
            }
        }
    }

    #[test]
    fn f64_random_bit_patterns() {
        let mut s = 0x2545_f491_4f6c_dd1d;
        for _ in 0..2_000_000 {
            let x = f64::from_bits(xorshift(&mut s) & !(1 << 63));
            if x > 0.0 && x.is_finite() {
                assert_eq!(model_f64(x), rust(format!("{x:e}")), "bits {:#x}", x.to_bits());
            }
        }
    }

    #[test]
    fn f64_short_decimals() {
        // Values written with few digits exercise the trailing-zero paths.
        let mut s = 0x1234_5678_9abc_def1;
        for _ in 0..300_000 {
            let r = xorshift(&mut s);
            let digits = r % 100_000;
            let exp = (r >> 32) as i64 % 640 - 320;
            let x: f64 = format!("{digits}e{exp}").parse().unwrap();
            if x > 0.0 && x.is_finite() {
                assert_eq!(model_f64(x), rust(format!("{x:e}")), "{digits}e{exp}");
            }
        }
    }

    #[test]
    fn f32_random_bit_patterns() {
        let mut s = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..2_000_000 {
            let x = f32::from_bits(xorshift(&mut s) as u32 & 0x7fff_ffff);
            if x > 0.0 && x.is_finite() {
                assert_eq!(model_f32(x), rust(format!("{x:e}")), "bits {:#x}", x.to_bits());
            }
        }
    }

    /// Every positive finite `f32`. Slow in debug builds: run with
    /// `cargo test --release -p tamp-codegen -- --ignored`.
    #[test]
    #[ignore]
    fn f32_exhaustive() {
        use std::thread;
        let threads = thread::available_parallelism().map_or(4, |n| n.get()) as u32;
        let end = 0x7f80_0000u32;
        let chunk = end / threads + 1;
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                thread::spawn(move || {
                    let lo = (t * chunk).max(1);
                    let hi = ((t + 1) * chunk).min(end);
                    for b in lo..hi {
                        let x = f32::from_bits(b);
                        assert_eq!(model_f32(x), rust(format!("{x:e}")), "bits {b:#x}");
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    }
}
