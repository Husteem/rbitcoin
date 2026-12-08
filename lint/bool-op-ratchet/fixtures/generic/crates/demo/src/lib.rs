fn counted(ready: bool, a: bool, b: bool, c: bool, x: bool, y: bool, z: bool) -> bool {
    let t1 = None::<bool> && ready;
    let t2 = Foo::<Bar<Baz>> && ready;
    let t3 = Foo::<Bar<Baz<Qux>>> && ready;
    let t4 = foo::<bool>() && ready;
    let t5 = Foo::Bar::<bool> && ready;
    let t6 = ready as bool && a;
    let t7 = ready as Foo<bool> && a;
    let t8 = ready as Foo<Bar<u8>> && a;
    let t9 = ready as fn() -> Foo<bool> && a;
    let t10 = Foo::<{ a < b && c }> && ready;
    let t12 = a > b && c;
    let t13 = a < b && c;
    let t14 = a >= b && c;
    let t15 = a <= b && c;
    let t16 = a >> b && c;
    let t17 = a << b && c;
    let t18: Foo<bool> = a && b;
    let t19 = x as u32 < y && z;
    let t20 = Foo::<{ a >> b && c }> && ready;
    let t21 = ready as Foo<fn() -> bool> && a;
    t1
}

fn body(a: bool, b: bool) -> Foo<bool> {
    a && b
}

fn borrows(a: bool, b: &bool) -> bool {
    let _ = a > &&*b;
    let _ = a < &&*b;
    let _ = a >= &&*b;
    let _ = a >> &&*b;
    let _ = Foo::Bar < bool > &&*b;
    let _ = a < b > &&*b;
    true
}
