const fn id<const N: usize>() -> usize {
    N
}

fn f(a: &&i32, b: i32, flag: bool) -> bool {
    let _ = id::<{ id::<1>() }>();
    let _ = id::<{ id::<{ 1 > 2 && flag }>() }>();
    let _ = id::<{ (1 > 2) && flag }>();
    let _ = id::<{ id::<1>() > 2 && flag }>();
    let _ = Foo::<(id::<1>())>();
    let _ = Foo::<[id::<1>(); 1]>();
    let _ = id::<{ a >> b && flag }>();
    let kept = a > b && flag;
    let _borrow = a > &&b;
    kept && flag
}
