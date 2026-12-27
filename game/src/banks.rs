//! BAS motion indices in converter fighter order. The builder and the game
//! share this table. Columns are strike, kick, power, sweep, retreat, advance.
pub const TRAVEL: [[u8; 6]; 9] = [
    [105, 35, 107, 77, 54, 55],
    [3, 55, 10, 92, 73, 74],
    [135, 47, 136, 85, 72, 73],
    [52, 29, 102, 59, 46, 47],
    [83, 55, 0, 90, 73, 74],
    [22, 57, 11, 94, 75, 76],
    [89, 58, 19, 88, 77, 78],
    [0, 57, 1, 94, 74, 75],
    [39, 74, 40, 102, 83, 84],
];
