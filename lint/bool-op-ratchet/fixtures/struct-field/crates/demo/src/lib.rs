struct Decl { field: &&i32 }

fn f(ready: bool, a: bool, b: &bool) -> bool {
    let _typed: &&i32 = &&*b;
    let _ = S { ok: { true } && ready };
    let _ = S { ok: a && ready, more: ready && a };
    let _ = S { inner: T { ok: a && ready } };
    let _ = S { ok: foo::<bool>() && ready };
    let _ = S { 0: a && ready };
    let _ = S { ok: (true) && ready };
    let _ = S { ok: a > b && ready };
    let _ = S { ok: a > &&*b };
    ready && a
}
