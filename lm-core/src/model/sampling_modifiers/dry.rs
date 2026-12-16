use burn::Tensor;
use burn::tensor::{Float, Int, TensorData};

use super::SamplingModifier;

/// Penalize tokens that would extend a repeated sequence.
pub struct DrySamplingModifier {
    pub allowed_length: usize,
    pub multiplier: f64,
    pub base: f64,
}

impl SamplingModifier for DrySamplingModifier {
    fn modify_logits(
        &mut self,
        inputs: Tensor<2, Int>,
        logits: Tensor<2, Float>,
    ) -> Tensor<2, Float> {
        let [_, vocab_size] = logits.dims();
        let Self {
            allowed_length,
            multiplier,
            base,
        } = *self;
        let input = inputs.into_data().try_into_vec::<i32>().unwrap();
        let last_tok_id = input.last().unwrap();

        let positions: Vec<usize> = input
            .iter()
            .enumerate()
            .filter_map(|(index, &value)| {
                if value == *last_tok_id && index != input.len() - 1 {
                    Some(index)
                } else {
                    None
                }
            })
            .collect();

        // At each position
        let mut depths = Vec::with_capacity(positions.len());

        for pos in positions.iter() {
            let mut depth = 1;

            loop {
                if depth > *pos {
                    depths.push(depth);
                    break;
                }

                let matched = if let Some(t) = input.get(pos - depth) {
                    if let Some(t_e) = input.get(input.len() - 1 - depth) {
                        t == t_e
                    } else {
                        false
                    }
                } else {
                    false
                };

                if matched {
                    depth += 1;
                } else {
                    depths.push(depth);
                    break;
                }
            }
        }

        let token_ids_to_penalize: Vec<(usize, usize)> = positions
            .iter()
            .enumerate()
            .map(|(index, i)| (input[i + 1] as usize, depths[index]))
            .collect();

        let mut penalties = Vec::with_capacity(vocab_size);

        for i in 0..vocab_size {
            let penalty = if let Some((_, depth)) = token_ids_to_penalize
                .iter()
                .filter(|(f, _)| *f == i)
                .max_by_key(|(_, depth)| depth)
            {
                if *depth >= allowed_length {
                    multiplier * base.powi(depth.saturating_sub(allowed_length) as i32)
                } else {
                    0.0
                }
            } else {
                0.0
            };

            penalties.push(penalty);
        }

        let penalties = Tensor::from_data(
            TensorData::new(penalties, [1, vocab_size]),
            &logits.device(),
        );
        logits.sub(penalties)
    }
}
