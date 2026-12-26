// Pictures as tensors of [channels, rows, columns] with values from 0 to 1. Only PNG and JPEG.
use super::{Direct, R, Rc, Value, allow, reason, tensor};
use Value::{Int, String as Text, Tensor as T};
use tensor::Tensor;

/// No side of a picture may be longer.
const WIDEST: usize = 16_384;
#[cfg(not(target_arch = "wasm32"))]
const MOST_BYTES: u64 = 1 << 29;
pub fn signature(n: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match n {
        "read_image" => (&["String"], "Tensor"),
        "write_image" | "overwrite_image" => (&["String", "Tensor"], "Unit"),
        "resize_image" => (&["Tensor", "Int", "Int"], "Tensor"),
        _ => return None,
    })
}
pub fn direct(n: &str) -> Option<Direct> {
    Some(match n {
        "read_image" => read_image,
        "write_image" => write_image,
        "overwrite_image" => overwrite_image,
        "resize_image" => resize_image,
        _ => return None,
    })
}
#[cold]
fn misused(n: &str, args: &[Value]) -> String {
    let (types, _) = signature(n).expect("a function of this file");
    if types.len() != args.len() {
        return format!("{n} expects {} arguments", types.len());
    }
    let wrong = args.iter().zip(types).find_map(|(x, t)| x.check(t).err());
    wrong.unwrap_or_else(|| format!("invalid arguments to {n}"))
}
fn fits(rows: usize, columns: usize) -> R<()> {
    if rows > WIDEST || columns > WIDEST {
        return Err(format!(
            "the picture is {columns} x {rows}, no side may be longer than {WIDEST}"
        ));
    }
    Ok(())
}
/// Channels, rows and columns of a picture that a program made.
fn sides(x: &Tensor) -> R<[usize; 3]> {
    x.shape.as_slice().try_into().map_err(|_| {
        format!(
            "a picture is a Tensor of [channels, rows, columns], got {:?}",
            x.shape
        )
    })
}
pub fn read_image(args: &[Value]) -> R<Value> {
    let [Text(path)] = args else {
        return Err(misused("read_image", args));
    };
    allow::read(path)?;
    let file = std::fs::File::open(path.as_str()).map_err(|e| format!("{path}: {}", reason(&e)))?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(format!("{path}: is not a file"));
    }
    decode(std::io::BufReader::new(file)).map_err(|e| format!("{path}: {e}"))
}
#[cfg(target_arch = "wasm32")]
fn decode(_: impl std::io::Read) -> R<Value> {
    Err("a web page reads no pictures".into())
}
#[cfg(target_arch = "wasm32")]
fn encode(_: &str, _: &Tensor) -> R<Vec<u8>> {
    Err("a web page writes no pictures".into())
}
#[cfg(not(target_arch = "wasm32"))]
use image::metadata::Orientation;
/// Whether rows become columns.
#[cfg(not(target_arch = "wasm32"))]
fn turns(way: Orientation) -> bool {
    use Orientation::*;
    matches!(way, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH)
}
/// Where in the file the row and column are that a picture shows at a place.
#[cfg(not(target_arch = "wasm32"))]
fn places(
    way: Orientation,
    rows: usize,
    columns: usize,
) -> impl Fn(usize, usize) -> (usize, usize) {
    use Orientation::*;
    move |r, c| match way {
        NoTransforms => (r, c),
        FlipHorizontal => (r, columns - 1 - c),
        FlipVertical => (rows - 1 - r, c),
        Rotate180 => (rows - 1 - r, columns - 1 - c),
        Rotate90 => (rows - 1 - c, r),
        Rotate270 => (c, columns - 1 - r),
        Rotate90FlipH => (c, r),
        Rotate270FlipH => (rows - 1 - c, columns - 1 - r),
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn decode(from: impl std::io::BufRead + std::io::Seek) -> R<Value> {
    use image::{ImageDecoder, ImageFormat, ImageReader};
    let broken = |e: image::ImageError| match e {
        image::ImageError::Limits(_) => "the picture is too large".to_string(),
        _ => "the picture is damaged or uses something Tai cannot read".into(),
    };
    let reader = ImageReader::new(from)
        .with_guessed_format()
        .map_err(|e| reason(&e).to_string())?;
    let mut reader = match reader.format() {
        Some(ImageFormat::Png | ImageFormat::Jpeg) => reader,
        _ => return Err("is not a PNG or JPEG picture".into()),
    };
    // The numbers of a file cannot make Tai ask for more memory than a picture may have.
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(WIDEST as u32);
    limits.max_image_height = Some(WIDEST as u32);
    limits.max_alloc = Some(MOST_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(broken)?;
    let (columns, rows) = decoder.dimensions();
    fits(rows as usize, columns as usize)?;
    let color = decoder.color_type();
    let channels = if color.has_color() { 3 } else { 1 };
    tensor::size(&[channels, rows as usize, columns as usize])?;
    // A camera keeps the picture as it held it and writes down which side is up.
    let turned = decoder.orientation().map_err(broken)?;
    let all = decoder.total_bytes();
    if all > MOST_BYTES {
        return Err("the picture is too large".into());
    }
    let mut bytes = vec![0; all as usize];
    decoder.read_image(&mut bytes).map_err(broken)?;
    // What a picture has besides its colors is how much shows through, which has no place here.
    let parts = color.channel_count() as usize;
    let wide = color.bytes_per_pixel() as usize == 2 * parts;
    let (rows, columns) = (rows as usize, columns as usize);
    let place = places(turned, rows, columns);
    let mut out = Vec::with_capacity(channels * rows * columns);
    let (new_rows, new_columns) = match turns(turned) {
        true => (columns, rows),
        false => (rows, columns),
    };
    let two = |x: &[u8]| f32::from(u16::from_ne_bytes([x[0], x[1]])) / 65535.;
    for c in 0..channels {
        if turned == Orientation::NoTransforms {
            match wide {
                true => out.extend(bytes[2 * c..].chunks(2).step_by(parts).map(two)),
                false => out.extend(
                    bytes[c..]
                        .iter()
                        .step_by(parts)
                        .map(|x| f32::from(*x) / 255.),
                ),
            }
            continue;
        }
        for r in 0..new_rows {
            for k in 0..new_columns {
                let (r, k) = place(r, k);
                let at = (r * columns + k) * parts + c;
                out.push(match wide {
                    true => two(&bytes[2 * at..]),
                    false => f32::from(bytes[at]) / 255.,
                })
            }
        }
    }
    Ok(tensor::make(vec![channels, new_rows, new_columns], out))
}
/// The bytes of a file whose name ends like this.
#[cfg(not(target_arch = "wasm32"))]
fn encode(path: &str, x: &Tensor) -> R<Vec<u8>> {
    use image::{ExtendedColorType, ImageEncoder, codecs};
    let [channels, rows, columns] = sides(x)?;
    fits(rows, columns)?;
    let color = match channels {
        1 => ExtendedColorType::L8,
        3 => ExtendedColorType::Rgb8,
        _ => return Err(format!("a picture has 1 or 3 channels, got {channels}")),
    };
    if x.data.iter().any(|x| x.is_nan()) {
        return Err("the picture has a value that is not a number".into());
    }
    let plane = rows * columns;
    let mut bytes = Vec::with_capacity(x.data.len());
    for i in 0..plane {
        for c in 0..channels {
            bytes.push((x.data[c * plane + i].clamp(0., 1.) * 255.).round() as u8)
        }
    }
    let mut out = vec![];
    let end = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let (w, h) = (columns as u32, rows as u32);
    match end.as_str() {
        "png" => codecs::png::PngEncoder::new(&mut out).write_image(&bytes, w, h, color),
        "jpg" | "jpeg" => codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .write_image(&bytes, w, h, color),
        _ => return Err("the name of a picture ends in .png, .jpg or .jpeg".into()),
    }
    .map_err(|_| "the picture cannot be written")?;
    Ok(out)
}
fn write(n: &str, args: &[Value], put: impl FnOnce(&str, &[u8]) -> R<()>) -> R<Value> {
    let [Text(path), x] = args else {
        return Err(misused(n, args));
    };
    let T(x) = super::autograd::plain(x) else {
        return Err(misused(n, args));
    };
    allow::write(path)?;
    let bytes = encode(path, &x).map_err(|e| format!("{path}: {e}"))?;
    put(path, &bytes)?;
    Ok(Value::Unit)
}
pub fn write_image(args: &[Value]) -> R<Value> {
    use std::io::Write;
    write("write_image", args, |path, bytes| {
        let file = std::fs::File::create_new(path);
        let done = file.and_then(|mut f| f.write_all(bytes));
        done.map_err(|e| format!("{path}: {}", reason(&e)))
    })
}
pub fn overwrite_image(args: &[Value]) -> R<Value> {
    use std::io::Write;
    write("overwrite_image", args, |path, bytes| {
        super::replace_file(path, |f| f.write_all(bytes))
    })
}
/// Which old values make a new one, and how much of each: the first, and their weights. When a
/// picture gets smaller, all values that the new one covers count.
fn weights(old: usize, new: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = old as f64 / new as f64;
    let reach = scale.max(1.);
    let of = |i: usize| {
        let middle = (i as f64 + 0.5) * scale;
        let first = (middle - reach + 0.5).max(0.) as usize;
        let end = ((middle + reach + 0.5) as usize).min(old);
        let near = |k| (1. - ((k as f64 + 0.5 - middle) / reach).abs()).max(0.);
        let all: Vec<f64> = (first..end).map(near).collect();
        let sum: f64 = all.iter().sum();
        (first, all.iter().map(|w| (w / sum) as f32).collect())
    };
    (0..new).map(of).collect()
}
pub fn resize_image(args: &[Value]) -> R<Value> {
    let [x, Int(high), Int(wide)] = args else {
        return Err(misused("resize_image", args));
    };
    let T(x) = super::autograd::plain(x) else {
        return Err(misused("resize_image", args));
    };
    let [channels, rows, columns] = sides(&x)?;
    let side = |n: i64| {
        let n = usize::try_from(n).ok().filter(|n| (1..=WIDEST).contains(n));
        n.ok_or_else(|| format!("a side of a picture is from 1 to {WIDEST}"))
    };
    let (high, wide) = (side(*high)?, side(*wide)?);
    let shape = vec![channels, high, wide];
    let len = tensor::size(&shape)?;
    tensor::size(&[channels, rows, wide])?;
    let (across, down) = (weights(columns, wide), weights(rows, high));
    let mut narrow = Vec::with_capacity(channels * rows * wide);
    for row in x.data.chunks_exact(columns) {
        for (first, all) in &across {
            narrow.push(
                all.iter()
                    .zip(&row[*first..])
                    .map(|(w, x)| w * x)
                    .sum::<f32>(),
            )
        }
    }
    let mut out = vec![0.; len];
    for (old, new) in narrow
        .chunks_exact(rows * wide)
        .zip(out.chunks_exact_mut(high * wide))
    {
        for ((first, all), new) in down.iter().zip(new.chunks_exact_mut(wide)) {
            for (w, old) in all.iter().zip(old[first * wide..].chunks_exact(wide)) {
                for (new, old) in new.iter_mut().zip(old) {
                    *new += w * old
                }
            }
        }
    }
    Ok(T(Rc::new(Tensor {
        shape,
        data: Rc::new(out.into()),
    })))
}
