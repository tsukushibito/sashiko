//! Approved shader modules for skinning, image layers and display conversion.
//! The application supplies the bytes. These digests are the trust root.
pub use sashiko_renderer_core::program::ShaderFormat;
use sashiko_renderer_core::program::{ShaderBinaries, ShaderImportError};
use sha2::{Digest, Sha256};

const fn digest(hex: &[u8; 64]) -> [u8; 32] {
    const fn digit(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("invalid shader digest"),
        }
    }
    let mut bytes = [0; 32];
    let mut i = 0;
    while i < 32 {
        bytes[i] = digit(hex[2 * i]) * 16 + digit(hex[2 * i + 1]);
        i += 1;
    }
    bytes
}

pub fn reviewed_digest(format: ShaderFormat, name: &str) -> Option<[u8; 32]> {
    use ShaderFormat::*;
    Some(match (name, format) {
        ("canvas.frag", SpirV) => {
            const { digest(b"dbfd1b62972343f1cbce239dcf1ee8f8ca3d847d4d482a98b5240730d1930fca") }
        }
        ("canvas.frag", Dxil) => {
            const { digest(b"757afc07d05e980d2bb2f8c3c37c02600ec21bfa12d0340c4d54c455e1953e40") }
        }
        ("canvas.frag", Wgsl) => {
            const { digest(b"503c2479e377fc33ee4ba8cf50886d252a1fb229de3213bd3f05568c1634881b") }
        }
        ("canvas_fill.frag", SpirV) => {
            const { digest(b"6fc7ebd9da429e3343b6637bb29e800d1f71b43ceadd08c470deefe7b57d67dc") }
        }
        ("canvas_fill.frag", Dxil) => {
            const { digest(b"5bcb2836d621668a78467bebbde2ac6105ee75656b81bca1faca2e60b3a6cf83") }
        }
        ("canvas_fill.frag", Wgsl) => {
            const { digest(b"4df9354ef188eaabdedd4809d7881464050c8c8c467ef4f2ed3ec1e4c8a2202a") }
        }
        ("output/sdr.frag", SpirV) => {
            const { digest(b"8dc9c5d0905ceeca5e4cedada4be51406175d22fe97afee9075c0bb5b658cba3") }
        }
        ("output/sdr.frag", Dxil) => {
            const { digest(b"8a848254cf289a7927cdad7a11bed889926a0378053be80096e482904366dc2e") }
        }
        ("output/sdr.frag", Wgsl) => {
            const { digest(b"fd81202e53ed0ee44afad158d9d0212cfb4ecb51c04cbe3a1161bf5374847b42") }
        }
        ("output/sdr_fxaa.frag", SpirV) => {
            const { digest(b"331b4c8e76255cdf938d2577b91ca0aeeff81487dc0c450c4a2de6eb82236154") }
        }
        ("output/sdr_fxaa.frag", Dxil) => {
            const { digest(b"47fdf3d038de571766eb74ab61372793664cc757d154c06246b371da398a9680") }
        }
        ("output/sdr_fxaa.frag", Wgsl) => {
            const { digest(b"922456cae2587bf957945a28bdc97a931ba989168824acaa2e6877fc2103809e") }
        }
        ("output/sdr_fxaa_linear.frag", SpirV) => {
            const { digest(b"6dd96f80079679988dce5a11b13db58474231ce1e9f6fcd502f46501700d3dc4") }
        }
        ("output/sdr_fxaa_linear.frag", Dxil) => {
            const { digest(b"f6f41b3d9216289c34b9fca51dd54e97dd99c33f042560cbeedb78804e666b28") }
        }
        ("output/sdr_fxaa_linear.frag", Wgsl) => {
            const { digest(b"9c53b37d8166c889567dc7a6059b1bd0464156d61cb3c17f348c447de6f9c9ef") }
        }
        ("output/sdr_linear.frag", SpirV) => {
            const { digest(b"c5acb3613f91053da18d40d8f6c7f422712ed67ac59dd84fe04244dc510499db") }
        }
        ("output/sdr_linear.frag", Dxil) => {
            const { digest(b"a3bb2ce6c59cf1f767e4d39bf181348ace05abb86026ce05617c081f658ef6b4") }
        }
        ("output/sdr_linear.frag", Wgsl) => {
            const { digest(b"1ebb5407b2b3fce154960d2205db80a8a860d6f1043ea86b232cfbcb06f29ce5") }
        }
        ("output/tone_neutral.frag", SpirV) => {
            const { digest(b"6efd6ba8f08d3bd1ae5b7ff0a223d170adcea8b05b7639e4b9c4964821feb7f3") }
        }
        ("output/tone_neutral.frag", Dxil) => {
            const { digest(b"373540105e87d177f70b5c2543d9bed8bf1a891f63e8e418ec7edf8d4c0614ff") }
        }
        ("output/tone_neutral.frag", Wgsl) => {
            const { digest(b"bc17f5bd5a1b77b73d93f0e7408927d4f1cbe0ad07ebaa2178393f1b4e9cfee4") }
        }
        ("skin.comp", SpirV) => {
            const { digest(b"83973db1496ef0de3255fe831abf51ea2955f656e6627d68179b63bef7aa6465") }
        }
        ("skin.comp", Dxil) => {
            const { digest(b"4e33c7b6416fb5bc5fc1a54ef318b5ca6db39e393ebd1d99d1067cbd7041bfae") }
        }
        ("skin.comp", Wgsl) => {
            const { digest(b"5a229efda505f8d671c2dad80da9a36c67592e740be9503841f28f48809d9e83") }
        }
        ("skin_uv1.comp", SpirV) => {
            const { digest(b"a531e6c99ca4760668a82ecca8e5187f24fd8c11a70dfa0f2a4b971d58d0017b") }
        }
        ("skin_uv1.comp", Dxil) => {
            const { digest(b"3d158097d4af0404e63c0d1c93a207c3d2bea18d33d53ec4656b8f026e2a6e94") }
        }
        ("skin_uv1.comp", Wgsl) => {
            const { digest(b"dba95f59840910d0c2b57818f5352c461bcf2fff8bc9f205bf09587c04cb649b") }
        }
        ("ui.frag", SpirV) => {
            const { digest(b"746d1f562467520e4a52cc5b1e3ad5af5fea458bddab9f80e75c5155014cabc6") }
        }
        ("ui.frag", Dxil) => {
            const { digest(b"951355aebc4b8a8e0ddc5466eeaae717705a99b2f82007eb13d000ef446aaf0e") }
        }
        ("ui.frag", Wgsl) => {
            const { digest(b"7c5b49dc7a48ed17fe7630a8b723a39d72fd8bec53b90f49d0cc566e138a5564") }
        }
        _ => return None,
    })
}

/// Check a cooked module for this name and backend and return its SHA-256 digest.
pub fn verify(
    format: ShaderFormat,
    name: &str,
    bytes: &[u8],
) -> Result<[u8; 32], ShaderImportError> {
    reviewed_digest(format, name)
        .filter(|digest| Sha256::digest(bytes)[..] == digest[..])
        .ok_or(ShaderImportError::InvalidDescriptor(
            "unrecognized standard shader bytes",
        ))
}

/// Import a single reviewed compute or fragment module for the selected backend.
pub(crate) fn module<'a>(
    format: ShaderFormat,
    name: &str,
    bytes: &'a [u8],
    samplers: &'static [(u32, u32)],
) -> Result<ShaderBinaries<&'a [u8]>, ShaderImportError> {
    verify(format, name, bytes)?;
    #[cfg(not(feature = "webgpu"))]
    let _ = samplers;
    match format {
        ShaderFormat::SpirV => Ok(ShaderBinaries::vulkan(bytes)),
        ShaderFormat::Dxil => Ok(ShaderBinaries::d3d12(bytes)),
        #[cfg(feature = "webgpu")]
        ShaderFormat::Wgsl => Ok(ShaderBinaries::webgpu(bytes, samplers)),
        #[cfg(not(feature = "webgpu"))]
        ShaderFormat::Wgsl => Err(ShaderImportError::MissingBinaries),
    }
}
