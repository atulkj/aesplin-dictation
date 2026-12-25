//! Aesplin: what MedASR hears, before it decides on any words.
//!
//! MedASR turns sound into text in 17 steps, its "blocks". Part of the way
//! through, its numbers describe how something sounded without forcing it into
//! words the model knows, which is what recognising a word a doctor taught
//! needs. The speech engine computes those numbers but only gives out the
//! text, so this file runs the first blocks itself, from the engine's own
//! model file.
//!
//! It follows transcribe-cpp's `arch/medasr/encoder.cpp`,
//! `conformer/conformer.cpp` and `transcribe-mel.cpp` step by step. The engine
//! also rounds what it multiplies to 8 bits and this doesn't, so the two agree
//! to about half a percent, not to the last digit.

use std::array::from_fn;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;
use std::thread::{available_parallelism, scope};

use anyhow::{bail, ensure, Context, Result};
use rustfft::{num_complex::Complex32, FftPlanner};

const WIDTH: usize = Ear::WIDTH;
/// The width inside a feed-forward layer.
const INNER: usize = 2048;
/// Attention works in 8 ways at once, each on its own 64 of the 512 values.
const HEADS: usize = 8;
const HEAD: usize = WIDTH / HEADS;
/// How many frames the depthwise convolution sees.
const KERNEL: usize = 32;
/// The front end hears 400 samples (25 ms) at a time, every 160 (10 ms), and
/// splits them into 128 bands of pitch.
const WINDOW: usize = 400;
const HOP: usize = 160;
const FFT: usize = 512;
const BANDS: usize = 128;
/// Samples in one of the frames that come out.
const FRAME: usize = 4 * HOP;
/// Frames it hears at once, as many as MedASR is ever given, and how many of
/// them it hears again together with the next ones.
const AT_ONCE: usize = 1000;
const AGAIN: usize = 100;

/// The settings this file is written for. A model with others is refused.
const SETTINGS: [(&str, f32); 11] = [
    ("stt.frontend.hop_length", HOP as f32),
    ("stt.frontend.log_clamp_min", 1e-5),
    ("stt.medasr.encoder.hidden", WIDTH as f32),
    ("stt.medasr.encoder.n_heads", HEADS as f32),
    ("stt.medasr.encoder.sub_stride", 2.0),
    ("stt.medasr.encoder.ff_residual_w0", 1.5),
    ("stt.medasr.encoder.ff_residual_w1", 0.5),
    ("stt.medasr.encoder.conv_residual_w0", 2.0),
    ("stt.medasr.encoder.conv_residual_w1", 1.0),
    ("stt.medasr.encoder.layer_norm_eps", 1e-6),
    ("stt.medasr.encoder.rope_theta", 10_000.0),
];

/// The tensors to read, and their sizes. Every block has those with a #.
const TENSORS: [(&str, &[usize]); 30] = [
    ("frontend.window", &[WINDOW]),
    ("frontend.mel_filterbank", &[BANDS, FFT / 2 + 1]),
    ("enc.subsampling.dense_0.weight", &[BANDS, WIDTH]),
    ("enc.subsampling.dense_0.bias", &[WIDTH]),
    ("enc.subsampling.conv_0.weight", &[5, WIDTH, WIDTH]),
    ("enc.subsampling.conv_0.bias", &[WIDTH]),
    ("enc.subsampling.conv_1.weight", &[5, WIDTH, 256]),
    ("enc.subsampling.conv_1.bias", &[256]),
    ("enc.subsampling.dense_1.weight", &[256, WIDTH]),
    ("enc.subsampling.dense_1.bias", &[WIDTH]),
    ("enc.blocks.#.norm_ff1.weight", &[WIDTH]),
    ("enc.blocks.#.ff1_up.weight", &[WIDTH, INNER]),
    ("enc.blocks.#.ff1_down.weight", &[INNER, WIDTH]),
    ("enc.blocks.#.norm_attn.weight", &[WIDTH]),
    ("enc.blocks.#.attn_q.weight", &[WIDTH, WIDTH]),
    ("enc.blocks.#.attn_k.weight", &[WIDTH, WIDTH]),
    ("enc.blocks.#.attn_v.weight", &[WIDTH, WIDTH]),
    ("enc.blocks.#.attn_o.weight", &[WIDTH, WIDTH]),
    ("enc.blocks.#.norm_conv.weight", &[WIDTH]),
    (
        "enc.blocks.#.conv_pointwise1.weight",
        &[1, WIDTH, 2 * WIDTH],
    ),
    ("enc.blocks.#.conv_depthwise.weight", &[KERNEL, 1, WIDTH]),
    ("enc.blocks.#.conv_bn.weight", &[WIDTH]),
    ("enc.blocks.#.conv_bn.bias", &[WIDTH]),
    ("enc.blocks.#.conv_bn.running_mean", &[WIDTH]),
    ("enc.blocks.#.conv_bn.running_var", &[WIDTH]),
    ("enc.blocks.#.conv_pointwise2.weight", &[1, WIDTH, WIDTH]),
    ("enc.blocks.#.norm_ff2.weight", &[WIDTH]),
    ("enc.blocks.#.ff2_up.weight", &[WIDTH, INNER]),
    ("enc.blocks.#.ff2_down.weight", &[INNER, WIDTH]),
    ("enc.blocks.#.norm_post.weight", &[WIDTH]),
];

/// The first blocks of MedASR.
pub struct Ear {
    tensors: HashMap<String, Matrix>,
    blocks: usize,
}

impl Ear {
    /// How many values describe one frame.
    pub const WIDTH: usize = 512;

    /// Reads the first `blocks` blocks of MedASR out of its model file.
    pub fn load(path: &Path, blocks: usize) -> Result<Ear> {
        ensure!(blocks > 0, "no blocks to read");
        let failed = || format!("can't read {}", path.display());
        let file = File::open(path).with_context(failed)?;
        let tensors = read(&mut BufReader::new(file), blocks).with_context(failed)?;
        Ok(Ear { tensors, blocks })
    }

    /// The output of the last loaded block for 16 kHz mono audio: a row of
    /// `WIDTH` values for every 40 ms. Under 145 ms is too short to give one.
    pub fn listen(&self, audio: &[f32]) -> Vec<f32> {
        in_pieces(audio, |audio| self.listen_at_once(audio))
    }

    fn listen_at_once(&self, audio: &[f32]) -> Vec<f32> {
        let mut x = self.log_mel(audio);
        let mut width = BANDS;
        for layer in ["dense_0", "conv_0", "conv_1", "dense_1"] {
            let tensor = |part| &self.tensors[&format!("enc.subsampling.{layer}.{part}")];
            let (weights, bias) = (tensor("weight"), tensor("bias").unpacked());
            // The convolutions see 5 frames at a time and move on by 2. That
            // makes frames of 40 ms out of the front end's 10 ms.
            let step = if weights.cols == width { 1 } else { 2 };
            let windows = x.windows(weights.cols).step_by(step * width);
            let mut y = vec![0.0; windows.len() * weights.rows];
            share_out(y.chunks_mut(64 * weights.rows).enumerate(), |(run, y)| {
                let windows = windows.clone().skip(64 * run).take(64);
                let windows: Vec<f32> = windows.flat_map(|x| transpose(x, width)).collect();
                let sums = product(weights, &windows);
                for ((y, sum), bias) in y.iter_mut().zip(sums).zip(bias.iter().cycle()) {
                    *y = sum + bias;
                    if layer != "dense_1" {
                        *y = y.max(0.0);
                    }
                }
            });
            (x, width) = (y, weights.rows);
        }
        if !x.is_empty() {
            (0..self.blocks).for_each(|block| self.run_block(block, &mut x));
        }
        x
    }

    /// How loud each band of pitch is, every 10 ms.
    fn log_mel(&self, audio: &[f32]) -> Vec<f32> {
        let fft = FftPlanner::new().plan_fft_forward(FFT);
        let window = self.tensors["frontend.window"].unpacked();
        let bands = self.tensors["frontend.mel_filterbank"].unpacked();
        let bands = Matrix::new(FFT / 2 + 1, &transpose(&bands, BANDS));
        let mut power = Vec::new();
        for audio in audio.windows(WINDOW).step_by(HOP) {
            let mut wave = [Complex32::default(); FFT];
            for ((wave, sample), window) in wave.iter_mut().zip(audio).zip(&window) {
                wave.re = sample * window;
            }
            fft.process(&mut wave);
            power.extend(wave[..bands.cols].iter().map(Complex32::norm_sqr));
        }
        let mut mel = product(&bands, &power);
        mel.iter_mut().for_each(|mel| *mel = mel.max(1e-5).ln());
        mel
    }

    /// Takes all frames through a block. Threads work on runs of frames, up to
    /// where a frame needs others: all of them for attention, its neighbours
    /// for convolution.
    fn run_block(&self, block: usize, x: &mut [f32]) {
        let tensor = |name: &str| &self.tensors[&format!("enc.blocks.{block}.{name}")];
        let feed_forward = |x: &mut [f32], which: usize| {
            let y = normalize(x, tensor(&format!("norm_ff{which}.weight")));
            let mut y = product(tensor(&format!("ff{which}_up.weight")), &y);
            silu(&mut y);
            let y = product(tensor(&format!("ff{which}_down.weight")), &y);
            mix(x, 1.5, &y, 0.5);
        };
        let frames = x.len() / WIDTH;
        // Short enough that a slow core doesn't hold up the others, long enough
        // that unpacking the weights again for each run costs little.
        let run = frames.div_ceil(4).next_multiple_of(4).clamp(4, 64);
        let size = run * WIDTH;

        // Attention: each frame takes in the values of all frames, most from
        // those whose keys fit its query best.
        let mut keys = vec![0.0; x.len()];
        let mut values = vec![0.0; x.len()];
        let runs = (0..).step_by(run).zip(x.chunks_mut(size));
        let runs = runs.zip(keys.chunks_mut(size).zip(values.chunks_mut(size)));
        share_out(runs, |((first, x), (keys, values))| {
            feed_forward(x, 1);
            let y = normalize(x, tensor("norm_attn.weight"));
            keys.copy_from_slice(&product(tensor("attn_k.weight"), &y));
            turn(keys, first);
            values.copy_from_slice(&product(tensor("attn_v.weight"), &y));
        });
        let head = |head| {
            let values = transpose(&part(&values, head), HEAD);
            let keys = Matrix::new(HEAD, &part(&keys, head));
            (keys, Matrix::new(frames, &values))
        };
        let heads: Vec<_> = (0..HEADS).map(head).collect();
        // The convolution sees 15 frames before its own and 16 after. Before
        // the first and after the last there is silence.
        let mut gated = vec![0.0; x.len() + (KERNEL - 1) * WIDTH];
        let runs = (0..).step_by(run).zip(x.chunks_mut(size));
        let runs = runs.zip(gated[15 * WIDTH..].chunks_mut(size));
        share_out(runs, |((first, x), gated)| {
            let y = normalize(x, tensor("norm_attn.weight"));
            let mut queries = product(tensor("attn_q.weight"), &y);
            turn(&mut queries, first);
            let mut heard = Vec::new();
            for (head, (keys, values)) in heads.iter().enumerate() {
                let mut scores = product(keys, &part(&queries, head));
                scores.chunks_exact_mut(frames).for_each(soft_max);
                heard.extend(transpose(&product(values, &scores), HEAD));
            }
            let heard = transpose(&heard, x.len() / WIDTH);
            mix(x, 1.0, &product(tensor("attn_o.weight"), &heard), 1.0);

            let y = normalize(x, tensor("norm_conv.weight"));
            let y = product(tensor("conv_pointwise1.weight"), &y);
            // The second half says how much of the first to let through.
            let gated = gated.as_chunks_mut::<WIDTH>().0.iter_mut();
            for (gated, y) in gated.zip(y.as_chunks::<{ 2 * WIDTH }>().0) {
                *gated = from_fn(|n| y[n] / (1.0 + exp(-y[WIDTH + n])));
            }
        });

        let kernel = transpose(&tensor("conv_depthwise.weight").unpacked(), KERNEL);
        let [scale, bias, mean, var] = ["weight", "bias", "running_mean", "running_var"]
            .map(|part| tensor(&format!("conv_bn.{part}")).unpacked());
        let runs = (0..).step_by(size).zip(x.chunks_mut(size));
        share_out(runs, |(start, x)| {
            let mut y = vec![0.0; x.len()];
            let near = gated[start..].windows(KERNEL * WIDTH).step_by(WIDTH);
            for (y, near) in y.as_chunks_mut::<WIDTH>().0.iter_mut().zip(near) {
                let near = near.as_chunks::<WIDTH>().0;
                for (kernel, near) in kernel.as_chunks::<WIDTH>().0.iter().zip(near) {
                    *y = from_fn(|n| y[n] + kernel[n] * near[n]);
                }
                *y = from_fn(|n| (y[n] - mean[n]) / (var[n] + 1e-5).sqrt() * scale[n] + bias[n]);
            }
            silu(&mut y);
            mix(x, 2.0, &product(tensor("conv_pointwise2.weight"), &y), 1.0);
            feed_forward(x, 2);
            x.copy_from_slice(&normalize(x, tensor("norm_post.weight")));
        });
    }
}

/// What `listen` hears in `audio`, given to it `AT_ONCE`.
fn in_pieces(audio: &[f32], listen: impl Fn(&[f32]) -> Vec<f32>) -> Vec<f32> {
    let piece = |first: usize| {
        let end = audio.len().min((first + AT_ONCE) * FRAME);
        listen(&audio[first * FRAME..end])
    };
    let mut heard = piece(0);
    let mut first = 0;
    while audio.len() > (first + AT_ONCE) * FRAME {
        first += AT_ONCE - AGAIN;
        // It hears less well where a piece starts and ends.
        heard.truncate((first + AGAIN / 2) * WIDTH);
        heard.extend(&piece(first)[AGAIN / 2 * WIDTH..]);
    }
    heard
}

/// Does `work` on each of `pieces`, on up to 4 threads.
fn share_out<T: Send>(pieces: impl Iterator<Item = T> + Send, work: impl Fn(T) + Sync) {
    let pieces = Mutex::new(pieces);
    // Apart from the work, so that no one has to wait for the lock meanwhile.
    let next = || pieces.lock().ok()?.next();
    let worker = || {
        while let Some(piece) = next() {
            work(piece);
        }
    };
    let threads = available_parallelism().map_or(1, usize::from).min(4);
    scope(|scope| {
        for _ in 1..threads {
            scope.spawn(worker);
        }
        worker();
    });
}

/// x = `keep` x + `add` y
fn mix(x: &mut [f32], keep: f32, y: &[f32], add: f32) {
    for (x, y) in x.iter_mut().zip(y) {
        *x = keep * *x + add * y;
    }
}

/// Layer normalisation: brings each frame to mean 0 and variance 1, then
/// scales each value.
fn normalize(x: &[f32], scale: &Matrix) -> Vec<f32> {
    let scale = scale.unpacked();
    let mean = |row: &[f32; WIDTH]| row.iter().fold(0.0f32, |a, b| a.algebraic_add(*b)) / 512.0;
    let mut out = x.to_vec();
    for row in out.as_chunks_mut::<WIDTH>().0 {
        let middle = mean(row);
        *row = row.map(|x| x - middle);
        let size = (mean(&row.map(|x| x * x)) + 1e-6).sqrt();
        *row = from_fn(|n| row[n] / size * scale[n]);
    }
    out
}

/// The activation x * sigmoid(x).
fn silu(x: &mut [f32]) {
    x.iter_mut().for_each(|x| *x /= 1.0 + exp(-*x));
}

/// Turns a query's scores into shares that add up to 1.
fn soft_max(scores: &mut [f32]) {
    let top = scores.iter().copied().fold(f32::MIN, f32::max);
    let mut sum = 0.0f32;
    for score in scores.iter_mut() {
        // 8 is the square root of HEAD.
        *score = exp((*score - top) / 8.0);
        sum = sum.algebraic_add(*score);
    }
    scores.iter_mut().for_each(|score| *score /= sum);
}

/// e to the power of x, to 5 digits near 0 and fewer far from it, where they
/// don't matter here. The library's `exp` takes one value at a time; the
/// compiler can do this one for several at once.
fn exp(x: f32) -> f32 {
    // It is e to the power of x / 256, eight times squared. That close to 0,
    // the first terms of the series are enough.
    let x = x.max(-87.0) / 256.0;
    (0..8).fold(1.0 + x * (1.0 + x * (0.5 + x / 6.0)), |y, _| y * y)
}

/// Rotary position embedding: in each head, turns every pair of values by an
/// angle that grows with the frame number, slower for each next pair.
fn turn(x: &mut [f32], first: usize) {
    for (frame, row) in (first..).zip(x.as_chunks_mut::<WIDTH>().0) {
        for pair in 0..HEAD / 2 {
            let speed = 10_000f32.powf(-2.0 * pair as f32 / HEAD as f32);
            let (sin, cos) = (frame as f32 * speed).sin_cos();
            for head in row.as_chunks_mut::<HEAD>().0 {
                let (a, b) = (head[pair], head[pair + HEAD / 2]);
                head[pair] = a * cos - b * sin;
                head[pair + HEAD / 2] = a * sin + b * cos;
            }
        }
    }
}

/// One head's values out of every row.
fn part(x: &[f32], head: usize) -> Vec<f32> {
    let rows = x.as_chunks::<WIDTH>().0.iter();
    let rows = rows.flat_map(|row| &row[head * HEAD..][..HEAD]);
    rows.copied().collect()
}

/// Swaps the rows and columns of a matrix with `cols` values to a row.
fn transpose(values: &[f32], cols: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(values.len());
    (0..cols).for_each(|col| out.extend(values[col..].iter().step_by(cols)));
    out
}

/// Rows of weights, packed as in the model file.
struct Matrix {
    cols: usize,
    rows: usize,
    /// 0 is f32. 1 is half precision. 8 is groups of 32 values: a scale in half
    /// precision, then a signed byte for each value.
    kind: u64,
    bytes: Vec<u8>,
}

impl Matrix {
    /// Packs plain numbers, `cols` to a row.
    fn new(cols: usize, values: &[f32]) -> Matrix {
        let bytes: Vec<_> = values.iter().map(|value| value.to_le_bytes()).collect();
        Matrix {
            cols,
            rows: values.len() / cols,
            kind: 0,
            bytes: bytes.into_flattened(),
        }
    }

    fn unpacked(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.cols * self.rows];
        self.unpack(0, &mut out);
        out
    }

    /// Fills in `out` with rows, starting at row `first`.
    #[inline(always)]
    fn unpack(&self, first: usize, out: &mut [f32]) {
        let start = first * self.cols;
        match self.kind {
            0 => {
                let values = out.iter_mut().zip(self.bytes[start * 4..].as_chunks().0);
                values.for_each(|(out, value)| *out = f32::from_le_bytes(*value));
            }
            1 => {
                let values = out.iter_mut().zip(self.bytes[start * 2..].as_chunks().0);
                values.for_each(|(out, value)| *out = half(*value));
            }
            _ => {
                let groups = self.bytes[start / 32 * 34..].as_chunks::<34>().0;
                for (out, group) in out.as_chunks_mut::<32>().0.iter_mut().zip(groups) {
                    let scale = half([group[0], group[1]]);
                    let values: [f32; 32] = from_fn(|n| f32::from(group[n + 2] as i8));
                    *out = values.map(|value| value * scale);
                }
            }
        }
    }
}

/// A half-precision number. Its exponent and digits are moved to their place
/// in an f32, which leaves it 2^112 too small.
#[inline(always)]
fn half(bytes: [u8; 2]) -> f32 {
    let bits = u32::from(u16::from_le_bytes(bytes));
    let size = f32::from_bits((bits & 0x7fff) << 13) * f32::from_bits(0x7780_0000);
    f32::from_bits(size.to_bits() | (bits & 0x8000) << 16)
}

/// The dot products of each row of `x` with each row of weights. Nearly all the
/// time goes here, so it is compiled twice: for any processor, and for those
/// with AVX2 and FMA, where it is twice as fast.
fn product(weights: &Matrix, x: &[f32]) -> Vec<f32> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
        // SAFETY: the processor has what it was compiled for.
        return unsafe { product_avx2(weights, x) };
    }
    product_any(weights, x)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn product_avx2(weights: &Matrix, x: &[f32]) -> Vec<f32> {
    product_any(weights, x)
}

/// This and all it calls has to be inlined, to be compiled for both.
#[inline(always)]
fn product_any(weights: &Matrix, x: &[f32]) -> Vec<f32> {
    let (cols, rows) = (weights.cols, weights.rows);
    let inputs = x.len() / cols;
    let mut out = vec![0.0; inputs * rows];
    // Unpacks about 64 KB at a time, to stay in the processor's cache.
    let at_once = (16_384 / cols).max(1).next_multiple_of(3);
    let mut unpacked = vec![0.0; at_once.min(rows) * cols];
    for first in (0..rows).step_by(at_once) {
        let count = at_once.min(rows - first);
        weights.unpack(first, &mut unpacked[..count * cols]);
        // Four rows of input by three of weights is what fits in the 16
        // registers. At the end, the last row is repeated to make up the
        // number, which only writes the same result again.
        for n in (0..inputs).step_by(4) {
            let n: [usize; 4] = from_fn(|i| (n + i).min(inputs - 1));
            let x = n.map(|n| &x[n * cols..][..cols]);
            for row in (0..count).step_by(3) {
                let row: [usize; 3] = from_fn(|i| (row + i).min(count - 1));
                let w = row.map(|row| &unpacked[row * cols..][..cols]);
                for (n, sums) in n.iter().zip(dots(x, w)) {
                    for (row, sum) in row.iter().zip(sums) {
                        out[n * rows + first + row] = sum;
                    }
                }
            }
        }
    }
    out
}

/// The dot products of each `x` with each `w`. The `algebraic` operations (from
/// Rust 1.98) let the compiler add up in any order, and so do many at once.
#[inline(always)]
fn dots(x: [&[f32]; 4], w: [&[f32]; 3]) -> [[f32; 3]; 4] {
    let x = x[0].iter().zip(x[1]).zip(x[2]).zip(x[3]);
    let w = w[0].iter().zip(w[1]).zip(w[2]);
    let mut sums = [[0.0f32; 3]; 4];
    for ((((x0, x1), x2), x3), ((w0, w1), w2)) in x.zip(w) {
        for (sums, x) in sums.iter_mut().zip([x0, x1, x2, x3]) {
            for (sum, w) in sums.iter_mut().zip([w0, w1, w2]) {
                *sum = sum.algebraic_add(x.algebraic_mul(*w));
            }
        }
    }
    sums
}

/// Reads what the first `blocks` blocks need out of a model file, which is in
/// the GGUF format: settings, a list of tensors, and then their data.
fn read(file: &mut (impl Read + Seek), blocks: usize) -> Result<HashMap<String, Matrix>> {
    // The letters GGUF, then version 3.
    ensure!(number(file, 8)? == 0x0003_4655_4747, "not a GGUF 3 file");
    let (tensor_count, setting_count) = (number(file, 8)?, number(file, 8)?);
    let mut settings = HashMap::new();
    for _ in 0..setting_count {
        let (name, kind) = (text(file)?, number(file, 4)?);
        settings.insert(name, setting(file, kind)?);
    }
    for (name, value) in SETTINGS {
        let found = settings.get(name);
        ensure!(found == Some(&value), "{name} is {found:?}, not {value}");
    }
    let mut list = HashMap::new();
    for _ in 0..tensor_count {
        let (name, count) = (text(file)?, number(file, 4)?);
        let size = |_| Ok(number(file, 8)? as usize);
        let sizes = (0..count).map(size).collect::<Result<Vec<_>>>()?;
        list.insert(name, (sizes, number(file, 4)?, number(file, 8)?));
    }
    let alignment = settings.get("general.alignment").map_or(32, |n| *n as u64);
    let data = file.stream_position()?.next_multiple_of(alignment.max(1));

    let named = |n: usize| TENSORS.map(|(name, sizes)| (name.replace('#', &n.to_string()), sizes));
    let wanted: HashMap<_, _> = (0..blocks).flat_map(named).collect();
    let mut tensors = HashMap::new();
    for (name, sizes) in wanted {
        let tensor = list.get(&name).with_context(|| format!("no {name}"))?;
        let (found, kind, place) = tensor;
        ensure!(found == sizes, "{name} is {found:?}, not {sizes:?}");
        let count: usize = sizes.iter().product();
        let size = match kind {
            0 => count * 4,
            1 => count * 2,
            8 if sizes[0].is_multiple_of(32) => count / 32 * 34,
            _ => bail!("{name} is of kind {kind}, which this can't read"),
        };
        let mut bytes = vec![0; size];
        file.seek(SeekFrom::Start(data.saturating_add(*place)))?;
        file.read_exact(&mut bytes)
            .context("the file is cut short")?;
        // The last size is how many rows of weights there are.
        let rows = sizes[sizes.len() - 1];
        let matrix = Matrix {
            cols: count / rows,
            rows,
            kind: *kind,
            bytes,
        };
        tensors.insert(name, matrix);
    }
    Ok(tensors)
}

/// Reads a whole number of `size` bytes, lowest byte first.
fn number(file: &mut impl Read, size: usize) -> Result<u64> {
    let mut bytes = [0; 8];
    file.read_exact(&mut bytes[..size])?;
    Ok(u64::from_le_bytes(bytes))
}

fn text(file: &mut impl Read) -> Result<String> {
    let mut text = String::new();
    let length = number(file, 8)?;
    file.take(length).read_to_string(&mut text)?;
    Ok(text)
}

/// Reads a setting. Only numbers are of use here, so the rest becomes NaN.
fn setting(file: &mut impl Read, kind: u64) -> Result<f32> {
    Ok(match kind {
        0 | 1 | 7 => number(file, 1)? as f32,
        2 | 3 => number(file, 2)? as f32,
        4 | 5 => number(file, 4)? as f32,
        6 => f32::from_bits(number(file, 4)? as u32),
        8 => text(file).map(|_| f32::NAN)?,
        9 => {
            let (kind, count) = (number(file, 4)?, number(file, 8)?);
            ensure!(kind != 9, "a list of lists");
            (0..count).try_for_each(|_| setting(file, kind).map(|_| ()))?;
            f32::NAN
        }
        10..=12 => number(file, 8)? as f32,
        _ => bail!("unknown kind of setting {kind}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Weights with a different value in every place.
    fn weights(kind: u64, cols: usize, rows: usize) -> Matrix {
        let bytes = (0..cols * rows).flat_map(|n| match kind {
            0 => (n as f32 * 0.7).sin().to_le_bytes().to_vec(),
            1 => (0x3000 + n as u16 % 0x1000).to_le_bytes().to_vec(),
            // Every 32 values start with their scale, here 1/8.
            _ if n % 32 == 0 => vec![0x00, 0x30, n as u8],
            _ => vec![(n * 5) as u8],
        });
        Matrix {
            cols,
            rows,
            kind,
            bytes: bytes.collect(),
        }
    }

    #[test]
    fn half_precision_numbers() {
        for (bits, value) in [
            (0x3c00u16, 1.0),
            (0xc000, -2.0),
            (0x3555, 0.333_251_95),
            (0x7bff, 65_504.0),
            (0x0001, 2f32.powi(-24)),
            (0x8000, -0.0),
        ] {
            assert_eq!(half(bits.to_le_bytes()).to_bits(), value.to_bits());
        }
    }

    #[test]
    fn groups_of_bytes_with_a_scale() {
        // Two rows of 32 values, with scales of 0.5 and -2.
        let bytes = [&[0x00, 0x38][..], &[3; 32], &[0x00, 0xc0], &[0x80; 32]].concat();
        let weights = Matrix {
            cols: 32,
            rows: 2,
            kind: 8,
            bytes,
        };
        assert_eq!(weights.unpacked(), [[1.5; 32], [256.0; 32]].concat());
        let mut second = [0.0; 32];
        weights.unpack(1, &mut second);
        assert_eq!(second, [256.0; 32]);
    }

    #[test]
    fn products_are_the_sums_they_stand_for() {
        for (kind, cols) in [(0, 1), (0, 37), (1, 5), (8, 64)] {
            // Mostly numbers that leave a group of 4 or 3 unfinished, and more
            // rows of weights than are unpacked at once.
            for (inputs, rows) in [(0, 2), (1, 1), (3, 2), (4, 3), (5, 7), (6, 300)] {
                let weights = weights(kind, cols, rows);
                let w = weights.unpacked();
                let x: Vec<f32> = (0..inputs * cols).map(|n| (n as f32).cos()).collect();
                for out in [product(&weights, &x), product_any(&weights, &x)] {
                    assert_eq!(out.len(), inputs * rows);
                    for (n, out) in out.iter().enumerate() {
                        let x = x[n / rows * cols..][..cols].iter();
                        let sum: f32 = x.zip(&w[n % rows * cols..]).map(|(x, w)| x * w).sum();
                        assert!((out - sum).abs() < 1e-3, "{out} is not {sum}");
                    }
                }
            }
        }
    }

    #[test]
    fn exp_is_close_to_the_library_s() {
        for n in -80..=80 {
            let x = n as f32 / 10.0;
            assert!((exp(x) / x.exp() - 1.0).abs() < 3e-5, "{x}");
        }
        assert!(exp(f32::MIN) < 1e-30 && 1.0 / exp(f32::MAX) == 0.0);
    }

    /// The start of a model file with one block: all of it but the data.
    fn header() -> Vec<u8> {
        let text = |text: &str| [&text.len().to_le_bytes(), text.as_bytes()].concat();
        let mut file = 0x0003_4655_4747u64.to_le_bytes().to_vec();
        file.extend(TENSORS.len().to_le_bytes());
        file.extend((SETTINGS.len() + 2).to_le_bytes());
        // A text, and a list of two texts.
        file.extend([text("name"), vec![8, 0, 0, 0], text("MedASR")].concat());
        file.extend([text("words"), vec![9, 0, 0, 0, 8, 0, 0, 0]].concat());
        file.extend([&2u64.to_le_bytes(), &text("a")[..], &text("b")].concat());
        for (name, value) in SETTINGS {
            file.extend([text(name), vec![6, 0, 0, 0]].concat());
            file.extend(value.to_le_bytes());
        }
        for (name, sizes) in TENSORS {
            file.extend(text(&name.replace('#', "0")));
            file.extend((sizes.len() as u32).to_le_bytes());
            sizes
                .iter()
                .for_each(|size| file.extend(size.to_le_bytes()));
            let kind = if sizes[0].is_multiple_of(32) { 8 } else { 1u32 };
            file.extend(kind.to_le_bytes());
            file.extend(0u64.to_le_bytes());
        }
        file
    }

    /// Reads the block with data after the header. The tensors all have the same
    /// place in it, and it is all zeros.
    fn read_with_data(header: Vec<u8>) -> Result<HashMap<String, Matrix>> {
        let file = [header, vec![0; 3_000_000]].concat();
        read(&mut Cursor::new(file), 1)
    }

    #[test]
    fn a_damaged_file_does_not_panic() {
        let file = header();
        let fails = |file: &[u8]| read(&mut Cursor::new(file), 1).is_err();
        for n in 0..file.len() {
            assert!(fails(&file[..n]), "cut at {n}");
            let mut file = file.clone();
            file[n] = !file[n];
            assert!(fails(&file), "damaged at {n}");
        }
        assert!(fails(&file), "no data");
        assert!(Ear::load(Path::new("no such file"), 1).is_err());
    }

    #[test]
    fn a_model_it_was_not_written_for_is_an_error() {
        assert!(read_with_data(header()).is_ok());
        let wrong: [(&[u8], &[u8], &str); 5] = [
            (b"GGUF", b"GGML", "not a GGUF 3 file"),
            (
                b"n_heads",
                b"n_hands",
                "stt.medasr.encoder.n_heads is None, not 8",
            ),
            (b"attn_q", b"attn_x", "no enc.blocks.0.attn_q.weight"),
            // The size of the window, 400, and then its kind.
            (
                b"\x90\x01\0\0\0\0\0\0\x01",
                b"\x91\x01\0\0\0\0\0\0\x01",
                "frontend.window is [401], not [400]",
            ),
            (
                b"\x90\x01\0\0\0\0\0\0\x01",
                b"\x90\x01\0\0\0\0\0\0\x02",
                "frontend.window is of kind 2, which this can't read",
            ),
        ];
        for (right, wrong, message) in wrong {
            let mut file = header();
            let mut places = file.windows(right.len());
            let place = places.position(|bytes| bytes == right).unwrap();
            file[place..][..right.len()].copy_from_slice(wrong);
            let error = read_with_data(file).err().unwrap();
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn a_frame_for_every_40_ms() {
        let tensors = read_with_data(header()).unwrap();
        let ear = Ear { tensors, blocks: 1 };
        for (samples, frames) in [(0, 0), (2_319, 0), (2_320, 1)] {
            let heard = ear.listen(&vec![0.1; samples]);
            assert_eq!(heard, vec![0.0; frames * Ear::WIDTH], "{samples}");
        }
    }

    #[test]
    fn a_long_recording_is_heard_in_pieces() {
        // Every sample is its own number, and a frame is the first of its own.
        let listen = |audio: &[f32]| {
            let frames = audio.windows(2_320).step_by(FRAME);
            frames.flat_map(|frame| [frame[0]; WIDTH]).collect()
        };
        for samples in [0, 640_000, 640_001, 1_216_000, 1_216_001, 3_000_000] {
            let audio: Vec<f32> = (0..samples).map(|n| n as f32).collect();
            assert!(in_pieces(&audio, listen) == listen(&audio), "{samples}");
        }
    }

    /// MEDASR=<medasr-Q8_0.gguf> cargo test --release -- --ignored
    #[test]
    #[ignore = "needs the model file"]
    fn hears_what_the_engine_hears() {
        let path = std::env::var_os("MEDASR").unwrap();
        let ear = Ear::load(Path::new(&path), 11).unwrap();
        let tone = |n| f64::sin(n as f64 * 0.1) * f64::sin(n as f64 * 0.001) * 0.3;
        let sound: Vec<f32> = (0..20_000).map(|n| tone(n) as f32).collect();
        let heard = ear.listen(&sound);
        assert_eq!(heard.len(), 28 * Ear::WIDTH);
        // The engine's own numbers for frame 10, with its rounding to 8 bits
        // taken out.
        let engine = [1.8433, 14.4246, -3.5297, -0.8808, 1.5205, -0.1397];
        for (ours, engine) in heard[10 * Ear::WIDTH..].iter().zip(engine) {
            assert!((ours - engine).abs() < 0.01, "{ours} is not {engine}");
        }
    }
}
