//! WASI Preview 1 command subset. The only descriptors are one bounded
//! stdin and stdout. No process environment, guest paths, time or sockets.
use wasmi::{
    Caller, Config, Engine, Error, Linker, Module, Store, StoreLimits, StoreLimitsBuilder, ValType,
};

const MAX: usize = 64 * 1024;
struct Pipes {
    input: Vec<u8>,
    cursor: usize,
    output: Vec<u8>,
    limits: StoreLimits,
}

fn transfer(
    mut caller: Caller<'_, Pipes>,
    fd: u32,
    ptr: u32,
    count: u32,
    len: u32,
    write: bool,
) -> Result<u32, Error> {
    if fd != u32::from(write) || count > 128 {
        return Err(Error::new("WASI descriptor refused"));
    }
    let memory = caller
        .get_export("memory")
        .and_then(|x| x.into_memory())
        .ok_or_else(|| Error::new("Missing memory"))?;
    let (buf, state) = memory.data_and_store_mut(&mut caller);
    let bad = || Error::new("Invalid WASI buffer");
    let mut moved = 0usize;
    for i in 0..count {
        let base = ptr as usize + i as usize * 8;
        let word = |at: usize| -> Result<usize, Error> {
            Ok(u32::from_le_bytes(
                buf.get(at..at + 4)
                    .ok_or_else(bad)?
                    .try_into()
                    .map_err(|_| bad())?,
            ) as usize)
        };
        let start = word(base)?;
        let size = word(base + 4)?;
        let bytes = buf.get_mut(start..start + size).ok_or_else(bad)?;
        if write {
            if size > MAX - state.output.len() {
                return Err(bad());
            }
            state.output.extend_from_slice(bytes);
            moved += size;
        } else {
            let n = size.min(state.input.len() - state.cursor);
            bytes[..n].copy_from_slice(&state.input[state.cursor..state.cursor + n]);
            state.cursor += n;
            moved += n;
            if n < size {
                break;
            }
        }
    }
    buf.get_mut(len as usize..len as usize + 4)
        .ok_or_else(bad)?
        .copy_from_slice(&(moved as u32).to_le_bytes());
    Ok(0)
}

pub(super) fn compile(bytes: &[u8]) -> Result<Module, Error> {
    let mut config = Config::default();
    config.consume_fuel(true);
    let module = Module::new(&Engine::new(&config), bytes)?;
    let signature = |ty: &wasmi::ExternType, args: &[ValType], results: &[ValType]| {
        ty.func()
            .is_some_and(|f| f.params() == args && f.results() == results)
    };
    if module.imports().any(|item| {
        item.module() != "wasi_snapshot_preview1"
            || !match item.name() {
                "fd_read" | "fd_write" => signature(item.ty(), &[ValType::I32; 4], &[ValType::I32]),
                "proc_exit" => signature(item.ty(), &[ValType::I32], &[]),
                _ => false,
            }
    }) || !module
        .get_export("_start")
        .is_some_and(|ty| signature(&ty, &[], &[]))
        || (module.imports().any(|item| item.name().starts_with("fd_"))
            && !matches!(
                module.get_export("memory"),
                Some(wasmi::ExternType::Memory(_))
            ))
    {
        return Err(Error::new("Invalid transform imports or entry point"));
    }
    Ok(module)
}
pub(super) fn invoke(module: &Module, input: Vec<u8>) -> Result<String, Error> {
    if input.len() > MAX {
        return Err(Error::new("Input too large"));
    }
    let engine = module.engine();
    let limits = StoreLimitsBuilder::new()
        .memory_size(16 * 1024 * 1024)
        .memories(1)
        .tables(1)
        .table_elements(4096)
        .instances(1)
        .build();
    let mut store = Store::new(
        engine,
        Pipes {
            input,
            output: vec![],
            cursor: 0,
            limits,
        },
    );
    store.limiter(|state| &mut state.limits);
    store.set_fuel(5_000_000)?;
    let mut linker = Linker::<Pipes>::new(engine);
    for (name, write) in [("fd_read", false), ("fd_write", true)] {
        linker.func_wrap(
            "wasi_snapshot_preview1",
            name,
            move |ctx: Caller<'_, Pipes>, fd: u32, p: u32, n: u32, len: u32| {
                transfer(ctx, fd, p, n, len, write)
            },
        )?;
    }
    linker.func_wrap(
        "wasi_snapshot_preview1",
        "proc_exit",
        |code: i32| -> Result<(), Error> { Err(Error::i32_exit(code)) },
    )?;
    let instance = linker.instantiate_and_start(&mut store, module)?;
    if let Err(e) = instance
        .get_typed_func::<(), ()>(&store, "_start")?
        .call(&mut store, ())
        && e.i32_exit_status() != Some(0)
    {
        return Err(e);
    }
    String::from_utf8(store.into_data().output).map_err(|_| Error::new("Expected UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuel_stops_an_unbounded_guest() {
        // (module (func (export "_start") (loop br 0)))
        let bytes = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x07\x0a\x01\x06_start\0\0\x0a\x09\x01\x07\0\x03\x40\x0c\0\x0b\x0b";
        let guest = compile(bytes).expect("valid command");
        assert!(invoke(&guest, vec![]).is_err());
        assert!(invoke(&guest, vec![0; MAX + 1]).is_err());
    }

    #[test]
    fn rejects_a_start_function_with_arguments() {
        let bytes = b"\0asm\x01\0\0\0\x01\x05\x01\x60\x01\x7f\0\x03\x02\x01\0\x07\x0a\x01\x06_start\0\0\x0a\x04\x01\x02\0\x0b";
        assert!(compile(bytes).is_err());
    }
}
