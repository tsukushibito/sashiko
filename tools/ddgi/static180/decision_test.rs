// Boundary inputs for the GPU decision shader, including five high outliers.
pub const EXPECT_STAGED: [u32; 11] = [0, 1, 0, 1, 1, 2, 0, 1, 1, 2, 3];
pub const EXPECT_DIRECT: [u32; 11] = [0, 0, 0, 0, 0, 3, 3, 3, 3, 3, 3];

pub fn fixture(step: usize) -> Vec<u8> {
    let (change, reached, changed) = match step {
        0 => (0.01f32, 100, true),
        1 => (0.04, 90, false),
        2 => (0.09, 95, false),
        3 | 7 => (0.04, 100, false),
        6 => (0.03, 95, false),
        _ => (0.01, 95, false),
    };
    let stride = (super::reduce::WINDOWS / super::reduce::PROBES) as usize;
    let mut records = vec![0; 100 * stride];
    for (i, record) in records.chunks_exact_mut(stride).enumerate() {
        let fields = [
            1,
            u32::from(changed && i == 0),
            u32::from(i < reached),
            if i < 95 {
                change.to_bits()
            } else {
                1f32.to_bits()
            },
        ];
        for (word, value) in record[stride - 16..].chunks_exact_mut(4).zip(fields) {
            word.copy_from_slice(&value.to_le_bytes());
        }
    }
    records
}
