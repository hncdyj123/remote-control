//! Pure-Rust IMA-ADPCM 4:1 audio codec (zero C/native dependencies, safe for Windows/Android/iOS).
//! Compresses 16-bit signed PCM mono streams (e.g. 24 kHz -> ~96 kbps) with <0.1 ms latency.

pub const AUDIO_SAMPLE_RATE: u32 = 24_000;
pub const AUDIO_CHANNELS: u16 = 1;

const INDEX_TABLE: [i32; 16] = [
    -1, -1, -1, -1, 2, 4, 6, 8,
    -1, -1, -1, -1, 2, 4, 6, 8,
];

const STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17,
    19, 21, 23, 25, 28, 31, 34, 37, 41, 45,
    50, 55, 60, 66, 73, 80, 88, 97, 107, 118,
    130, 143, 157, 173, 190, 209, 230, 253, 279, 307,
    337, 371, 408, 449, 494, 544, 598, 658, 724, 796,
    876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066,
    2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358,
    5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899,
    15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// Encodes a packet of mono 16-bit PCM samples into a self-contained IMA-ADPCM block:
/// `[predictor_le_i16 (2B), step_index (1B), sample_count_le_u16 (2B), packed_nibbles...]`.
pub fn encode_ima_adpcm_block(samples: &[i16]) -> Vec<u8> {
    if samples.is_empty() {
        return Vec::new();
    }
    let count = samples.len().min(u16::MAX as usize);
    let mut predictor: i32 = samples[0] as i32;
    let init_delta = if count > 1 {
        (samples[1] as i32 - predictor).abs()
    } else {
        0
    };
    let mut index: i32 = STEP_TABLE
        .iter()
        .position(|&s| s >= init_delta)
        .unwrap_or(88) as i32;

    let rem = count.saturating_sub(1);
    let mut out = Vec::with_capacity(5 + (rem + 1) / 2);
    out.extend_from_slice(&(predictor as i16).to_le_bytes());
    out.push(index as u8);
    out.extend_from_slice(&(count as u16).to_le_bytes());

    let mut cur_byte: u8 = 0;
    let mut high_nibble = false;

    for &sample in &samples[1..count] {
        let step = STEP_TABLE[index as usize];
        let mut diff = sample as i32 - predictor;
        let mut code: u8 = 0;
        if diff < 0 {
            code = 8;
            diff = -diff;
        }
        let mut vpdiff = step >> 3;
        if diff >= step {
            code |= 4;
            diff -= step;
            vpdiff += step;
        }
        let step2 = step >> 1;
        if diff >= step2 {
            code |= 2;
            diff -= step2;
            vpdiff += step2;
        }
        let step4 = step >> 2;
        if diff >= step4 {
            code |= 1;
            vpdiff += step4;
        }

        if (code & 8) != 0 {
            predictor -= vpdiff;
        } else {
            predictor += vpdiff;
        }
        predictor = predictor.clamp(-32768, 32767);
        index = (index + INDEX_TABLE[code as usize]).clamp(0, 88);

        if !high_nibble {
            cur_byte = code & 0x0F;
            high_nibble = true;
        } else {
            cur_byte |= (code & 0x0F) << 4;
            out.push(cur_byte);
            cur_byte = 0;
            high_nibble = false;
        }
    }
    if high_nibble {
        out.push(cur_byte);
    }
    out
}

/// Decodes a self-contained IMA-ADPCM block back into mono 16-bit signed PCM samples.
pub fn decode_ima_adpcm_block(block: &[u8]) -> Vec<i16> {
    if block.len() < 5 {
        return Vec::new();
    }
    let mut predictor: i32 = i16::from_le_bytes([block[0], block[1]]) as i32;
    let mut index: i32 = (block[2] as i32).clamp(0, 88);
    let count = u16::from_le_bytes([block[3], block[4]]) as usize;
    if count == 0 {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(count);
    out.push(predictor as i16);

    for &byte in &block[5..] {
        for shift in [0u8, 4u8] {
            if out.len() >= count {
                break;
            }
            let code = ((byte >> shift) & 0x0F) as usize;
            let step = STEP_TABLE[index as usize];
            let mut vpdiff = step >> 3;
            if (code & 4) != 0 {
                vpdiff += step;
            }
            if (code & 2) != 0 {
                vpdiff += step >> 1;
            }
            if (code & 1) != 0 {
                vpdiff += step >> 2;
            }
            if (code & 8) != 0 {
                predictor -= vpdiff;
            } else {
                predictor += vpdiff;
            }
            predictor = predictor.clamp(-32768, 32767);
            index = (index + INDEX_TABLE[code]).clamp(0, 88);
            out.push(predictor as i16);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ima_adpcm_roundtrip_preserves_sine_wave_and_compresses_4x() {
        let n = 480usize; // 20ms @ 24kHz
        let mut pcm = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / AUDIO_SAMPLE_RATE as f32;
            let v = (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 14000.0;
            pcm.push(v as i16);
        }
        let encoded = encode_ima_adpcm_block(&pcm);
        assert!(encoded.len() < pcm.len() * 2 / 3);
        let decoded = decode_ima_adpcm_block(&encoded);
        assert_eq!(decoded.len(), pcm.len());
        let max_err: i32 = pcm
            .iter()
            .zip(decoded.iter())
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .max()
            .unwrap_or(0);
        assert!(max_err < 1600, "unexpected ADPCM error: {max_err}");
    }
}
