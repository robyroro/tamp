//! Native code generation for verified Tamp IR.
//!
//! Each IR function becomes a Cranelift function in one object file, next to
//! a small runtime generated directly as Cranelift IR: integer and bool
//! printing, one trap handler per trap kind, and the C `main` entry point.
//! The runtime imports only `write`/`_write`, `exit`, `memcpy` (through
//! Cranelift's memory-copy helper) and, on Windows, `_setmode`. The object is
//! linked into an executable by the platform linker (see [`link`]).
//!
//! Every check the interpreter performs (overflow, division, shifts,
//! conversions, bounds) is emitted as an explicit branch to a cold trap block,
//! so native code and the interpreter trap in the same situations.

mod emit;
mod float;
pub mod link;
mod runtime;

use cranelift_codegen::settings::{self, Configurable};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::fmt;
use tamp_ir::Module;

#[derive(Debug)]
pub enum CodegenError {
    /// The host target is not supported by Cranelift or by this backend.
    UnsupportedTarget(String),
    /// Cranelift rejected generated code. This is a compiler bug.
    Backend(String),
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CodegenError::UnsupportedTarget(m) => write!(f, "unsupported target: {m}"),
            CodegenError::Backend(m) => write!(f, "code generation failed: {m}"),
        }
    }
}

impl std::error::Error for CodegenError {}

pub(crate) fn backend<E: fmt::Display>(e: E) -> CodegenError {
    CodegenError::Backend(e.to_string())
}

/// Optimization level passed to Cranelift.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptLevel {
    None,
    Speed,
}

/// Compiles a verified module with a `main` function into a native object
/// file for the host target.
pub fn compile_object(m: &Module, opt: OptLevel) -> Result<Vec<u8>, CodegenError> {
    let triple = target_lexicon::HOST;
    let mut flags = settings::builder();
    let set = |f: &mut settings::Builder, k: &str, v: &str| f.set(k, v).map_err(backend);
    set(
        &mut flags,
        "opt_level",
        match opt {
            OptLevel::None => "none",
            OptLevel::Speed => "speed",
        },
    )?;
    // Large stack frames (arrays) must touch every guard page in order.
    set(&mut flags, "enable_probestack", "true")?;
    set(&mut flags, "probestack_strategy", "inline")?;
    set(
        &mut flags,
        "is_pic",
        if runtime::is_windows() { "false" } else { "true" },
    )?;
    set(&mut flags, "enable_verifier", "true")?;

    let isa_builder =
        cranelift_native::builder().map_err(|e| CodegenError::UnsupportedTarget(format!("{triple}: {e}")))?;
    let isa = isa_builder
        .finish(settings::Flags::new(flags))
        .map_err(|e| CodegenError::UnsupportedTarget(format!("{triple}: {e}")))?;
    let builder = ObjectBuilder::new(isa, "tamp_program", cranelift_module::default_libcall_names())
        .map_err(backend)?;
    let mut obj = ObjectModule::new(builder);

    let rt = runtime::Runtime::declare(&mut obj, prints_floats(m))?;
    let funcs = emit::declare_functions(&mut obj, m)?;
    let frames: Vec<u64> = m.funcs.iter().map(emit::frame_estimate).collect();
    for (i, f) in m.funcs.iter().enumerate() {
        emit::define_function(&mut obj, f, &funcs, &frames, funcs[i], &rt)?;
    }
    rt.define(&mut obj, m, &funcs, &frames)?;
    let product = obj.finish();
    product.emit().map_err(backend)
}

/// Whether any function prints a float. The float printer and its tables
/// (about 11 KB) are only put in executables that need them.
fn prints_floats(m: &Module) -> bool {
    m.funcs.iter().any(|f| {
        f.blocks.iter().flat_map(|b| &b.insts).any(|i| match i {
            tamp_ir::ir::Inst::Print { value } => f.temp_type(*value).is_float(),
            _ => false,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(src: &str) -> Vec<u8> {
        let (p, d) = tamp_syntax::parse_source(src);
        assert!(d.is_empty(), "{d:#?}");
        let (h, d) = tamp_sema::check_program(&p, tamp_sema::Options { require_main: true });
        assert!(d.is_empty(), "{d:#?}");
        compile_object(&tamp_ir::lower_program(&h), OptLevel::Speed).expect("compiles")
    }

    fn has_symbol(obj: &[u8], name: &str) -> bool {
        obj.windows(name.len()).any(|w| w == name.as_bytes())
    }

    #[test]
    fn float_printer_only_when_a_float_is_printed() {
        let ints = object("fn main(){let x=1.5;print(i64(x));}");
        let floats = object("fn main(){let x:f32=1.5;print(x);}");
        for name in ["__tamp_rt_print_float", "__tamp_rt_pow5_inv"] {
            assert!(!has_symbol(&ints, name), "{name} in an integer-only program");
            assert!(has_symbol(&floats, name), "{name} missing");
        }
        // The tables alone are 10,688 bytes.
        assert!(
            floats.len() > ints.len() + 10_688,
            "{} vs {}",
            floats.len(),
            ints.len()
        );
    }
}
