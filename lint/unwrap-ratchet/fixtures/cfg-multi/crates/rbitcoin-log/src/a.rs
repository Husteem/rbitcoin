#[cfg(unix)]
#[cfg(test)]
fn test_only() {
    let _ = Some(1).unwrap();
}

#[cfg(test)]
#[allow(dead_code)]
fn allowed() {
    let _ = Some(2).unwrap();
}

fn prod() {
    let _ = Some(3).unwrap();
}
