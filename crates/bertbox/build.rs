use vergen_gix::{Emitter, Gix};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gix = Gix::builder().sha(true).dirty(true).build();
    Emitter::default().add_instructions(&gix)?.emit_and_set()?;
    let suffix = match std::env::var("VERGEN_GIT_SHA") {
        Ok(hash) if !env!("CARGO_PKG_VERSION_PRE").is_empty() => {
            let dirty = match std::env::var("VERGEN_GIT_DIRTY").as_deref() {
                Ok("true") => "-dirty",
                _ => "",
            };
            format!("+{hash}{dirty}")
        }
        _ => String::new(),
    };
    println!("cargo::rustc-env=VERSION_SUFFIX={suffix}");
    Ok(())
}
