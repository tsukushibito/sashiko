//! Column-major 4x4 reconstruction shared by raster views and motion volumes.
use sashiko_renderer_core::graph::GraphError;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Inverse([[f32; 4]; 4]);

impl Inverse {
    pub(crate) fn new(matrix: [[f32; 4]; 4]) -> Result<Self, GraphError> {
        // Use f64 and partial pivoting until rounding the final shader inputs.
        let mut rows = std::array::from_fn::<_, 4, _>(|row| {
            let mut values = [0.0; 8];
            for (column, values_column) in matrix.iter().enumerate() {
                values[column] = f64::from(values_column[row]);
            }
            values[4 + row] = 1.0;
            values
        });
        for column in 0..4 {
            let pivot = (column..4)
                .max_by(|&a, &b| rows[a][column].abs().total_cmp(&rows[b][column].abs()))
                .unwrap();
            rows.swap(column, pivot);
            let diagonal = rows[column][column];
            if !diagonal.is_finite() || diagonal == 0.0 {
                return Err(GraphError::invalid_input(
                    "reconstruction needs an invertible matrix",
                ));
            }
            for value in &mut rows[column] {
                *value /= diagonal;
            }
            let normalized = rows[column];
            for (row_index, row) in rows.iter_mut().enumerate() {
                if row_index != column {
                    let factor = row[column];
                    for (value, reference) in row.iter_mut().zip(normalized) {
                        *value -= factor * reference;
                    }
                }
            }
        }

        let columns = std::array::from_fn(|i| std::array::from_fn(|j| rows[j][4 + i] as f32));
        if !columns.as_flattened().iter().all(|v| v.is_finite()) {
            return Err(GraphError::invalid_input("inverse matrix is not finite"));
        }
        Ok(Self(columns))
    }

    pub(crate) fn columns(self) -> [[f32; 4]; 4] {
        self.0
    }

    pub(crate) fn to_le_bytes(self) -> [u8; 64] {
        let mut bytes = [0; 64];
        for (out, value) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.0.as_flattened())
        {
            *out = value.to_le_bytes();
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_view_projection_reconstructs_a_world_position() {
        let matrix = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 2.0, 0.0, 0.0],
            [0.0, 0.0, -1.001, -1.0],
            [0.25, -0.5, -0.1, 0.0],
        ];
        let bytes = Inverse::new(matrix).unwrap().to_le_bytes();
        let words = bytes.as_chunks::<4>().0;
        let inverse = std::array::from_fn(|column| {
            std::array::from_fn(|row| f32::from_le_bytes(words[column * 4 + row]))
        });
        let multiply = |matrix: [[f32; 4]; 4], vector: [f32; 4]| {
            std::array::from_fn(|row| {
                matrix
                    .iter()
                    .zip(vector)
                    .map(|(col, scale)| col[row] * scale)
                    .sum::<f32>()
            })
        };
        let world = [0.5, -0.75, 0.25, 1.0];
        let clip = multiply(matrix, world);
        let restored = multiply(inverse, clip);
        for (actual, expected) in restored.into_iter().zip(world) {
            assert!((actual - expected).abs() <= 1e-4);
        }
        assert!(Inverse::new([[0.0; 4]; 4]).is_err());
    }
}
