pub fn format_size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1048576 {
        format!("{:.1} KiB", n as f64 / 1024.0)
    } else if n < 1073741824 {
        format!("{:.1} MiB", n as f64 / 1048576.0)
    } else {
        format!("{:.1} GiB", n as f64 / 1073741824.0)
    }
}
