pub const TABLE_TOP: i32 = 88;
pub const FOOTER: i32 = 38;
pub const ROW: u32 = 20;
pub const HEADER: u32 = 22;
pub fn visible_rows(height: u32) -> usize {
    ((height as i32 - TABLE_TOP - FOOTER - HEADER as i32).max(ROW as i32) / ROW as i32) as usize
}
pub fn column_cuts(width: i32, columns: &[u16; 3]) -> [i32; 5] {
    [
        0,
        width * columns[0] as i32 / 1000,
        width * columns[1] as i32 / 1000,
        width * columns[2] as i32 / 1000,
        width - 12,
    ]
}
