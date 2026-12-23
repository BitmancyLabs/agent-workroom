//! Random bytes no one can guess ahead.

/// Bytes from the kernel's random source.
pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut buf = [0u8; N];
    let mut filled = 0;
    while filled < N {
        let n = rustix::rand::getrandom(&mut buf[filled..], rustix::rand::GetRandomFlags::empty())
            .map_err(|e| format!("no random bytes from the kernel: {e}"))?;
        filled += n;
    }
    Ok(buf)
}
