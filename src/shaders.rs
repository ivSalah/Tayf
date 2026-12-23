use crate::config::AppConfig;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;

/// Precompiled HLSL DXBC bytecodes, cached on disk keyed by a hash of the HLSL source.
pub struct ShaderBytecodes {
    pub trans_vs: Vec<u8>,
    pub trans_ps: Vec<u8>,
    pub picker_vs: Vec<u8>,
    pub picker_ps: Vec<u8>,
    pub source_hash: [u8; 16],
    pub loaded_from_cache: bool,
}

const SHADER_CACHE_MAGIC: &[u8; 8] = b"WFSHD002";
static CACHED_SHADERS: OnceLock<Result<ShaderBytecodes, String>> = OnceLock::new();

/// Computes a deterministic 128-bit hash of both HLSL sources so any shader edit invalidates the disk cache.
pub fn shader_source_hash() -> [u8; 16] {
    fn fnv1a_with_seed(seed: u64, parts: &[&[u8]]) -> u64 {
        let mut h = seed;
        for part in parts {
            for &b in *part {
                h ^= u64::from(b);
                h = h.wrapping_mul(1099511628211);
            }
            h ^= 0xFF;
            h = h.wrapping_mul(1099511628211);
        }
        h
    }
    let parts: &[&[u8]] = &[
        TRANSITION_HLSL.as_bytes(),
        PICKER_CARD_HLSL.as_bytes(),
    ];
    let h1 = fnv1a_with_seed(14695981039346656037, parts);
    let h2 = fnv1a_with_seed(0x9E37_79B9_7F4A_7C15, parts);
    let mut out = [0u8; 16];
    out[0..8].copy_from_slice(&h1.to_le_bytes());
    out[8..16].copy_from_slice(&h2.to_le_bytes());
    out
}

pub fn shader_source_hash_hex() -> String {
    let mut s = String::with_capacity(32);
    for b in shader_source_hash() {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

pub fn shader_cache_path() -> PathBuf {
    AppConfig::cache_dir().join("shaders.bin")
}

pub fn compile_hlsl_bytes(source: &str, entry: &str, target: &str) -> Result<Vec<u8>, String> {
    let entry_c = std::ffi::CString::new(entry).map_err(|e| format!("Invalid entry name: {e}"))?;
    let target_c = std::ffi::CString::new(target).map_err(|e| format!("Invalid target name: {e}"))?;
    let mut blob: Option<ID3DBlob> = None;
    let mut err: Option<ID3DBlob> = None;
    unsafe {
        let hr = D3DCompile(
            source.as_ptr() as *const _,
            source.len(),
            None,
            None,
            None,
            windows::core::PCSTR(entry_c.as_ptr() as *const u8),
            windows::core::PCSTR(target_c.as_ptr() as *const u8),
            1 << 15,
            0,
            &mut blob,
            Some(&mut err),
        );
        if hr.is_err() || blob.is_none() {
            let msg = if let Some(eb) = err {
                let slice = std::slice::from_raw_parts(
                    eb.GetBufferPointer() as *const u8,
                    eb.GetBufferSize(),
                );
                String::from_utf8_lossy(slice).into_owned()
            } else {
                format!("D3DCompile failed: {hr:?}")
            };
            return Err(msg);
        }
        let b = blob.ok_or_else(|| "D3DCompile returned null blob".to_string())?;
        let slice = std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize());
        Ok(slice.to_vec())
    }
}

pub fn load_shader_cache_for_hash(expected_hash: [u8; 16]) -> Option<ShaderBytecodes> {
    let data = fs::read(shader_cache_path()).ok()?;
    if data.len() < 8 + 16 + 16 || &data[0..8] != SHADER_CACHE_MAGIC {
        return None;
    }
    if data[8..24] != expected_hash {
        return None;
    }
    let mut off = 24usize;
    let mut read_vec = || -> Option<Vec<u8>> {
        if off + 4 > data.len() {
            return None;
        }
        let len = u32::from_le_bytes(data[off..off + 4].try_into().ok()?) as usize;
        off += 4;
        if off + len > data.len() {
            return None;
        }
        let out = data[off..off + len].to_vec();
        off += len;
        Some(out)
    };
    let trans_vs = read_vec()?;
    let trans_ps = read_vec()?;
    let picker_vs = read_vec()?;
    let picker_ps = read_vec()?;
    if off != data.len() {
        return None;
    }
    Some(ShaderBytecodes {
        trans_vs,
        trans_ps,
        picker_vs,
        picker_ps,
        source_hash: expected_hash,
        loaded_from_cache: true,
    })
}

fn save_shader_cache(sc: &ShaderBytecodes) {
    let path = shader_cache_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut out = Vec::with_capacity(
        40 + sc.trans_vs.len() + sc.trans_ps.len() + sc.picker_vs.len() + sc.picker_ps.len(),
    );
    out.extend_from_slice(SHADER_CACHE_MAGIC);
    out.extend_from_slice(&sc.source_hash);
    for v in [&sc.trans_vs, &sc.trans_ps, &sc.picker_vs, &sc.picker_ps] {
        out.extend_from_slice(&(v.len() as u32).to_le_bytes());
        out.extend_from_slice(v);
    }
    let tmp = path.with_extension("bin.tmp");
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn get_shader_bytecodes() -> Result<&'static ShaderBytecodes, String> {
    match CACHED_SHADERS.get_or_init(|| {
        let expected_hash = shader_source_hash();
        if let Some(cached) = load_shader_cache_for_hash(expected_hash) {
            return Ok(cached);
        }
        let sc = ShaderBytecodes {
            trans_vs: compile_hlsl_bytes(TRANSITION_HLSL, "VSMain", "vs_5_0")?,
            trans_ps: compile_hlsl_bytes(TRANSITION_HLSL, "PSMain", "ps_5_0")?,
            picker_vs: compile_hlsl_bytes(PICKER_CARD_HLSL, "VSMain", "vs_5_0")?,
            picker_ps: compile_hlsl_bytes(PICKER_CARD_HLSL, "PSMain", "ps_5_0")?,
            source_hash: expected_hash,
            loaded_from_cache: false,
        };
        save_shader_cache(&sc);
        Ok(sc)
    }) {
        Ok(sc) => Ok(sc),
        Err(e) => Err(e.clone()),
    }
}

/// Direct3D 11 HLSL Shader Model 5.0 (vs_5_0 + ps_5_0) for full-screen GPU wallpaper transitions.
pub const TRANSITION_HLSL: &str = r#"
Texture2D oldTex : register(t0);
Texture2D newTex : register(t1);
SamplerState linSampler : register(s0);

cbuffer TransitionCB : register(b0)
{
    float Progress;
    float Mode;
    float Aspect;
    float Feather;
    float2 Origin;
    float2 OldUvScale;
    float2 NewUvScale;
    float Intensity;
    float Pad0;
};

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

VSOut VSMain(uint id : SV_VertexID)
{
    VSOut o;
    float2 p = float2((id == 1) ? 3.0 : -1.0, (id == 2) ? -3.0 : 1.0);
    o.pos = float4(p, 0.0, 1.0);
    o.uv  = float2((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return o;
}

float hash21(float2 p)
{
    p = frac(p * float2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return frac(p.x * p.y);
}

float vnoise(float2 p)
{
    float2 i = floor(p);
    float2 u = frac(p);
    u = u * u * (3.0 - 2.0 * u);
    float a = hash21(i);
    float b = hash21(i + float2(1.0, 0.0));
    float c = hash21(i + float2(0.0, 1.0));
    float d = hash21(i + float2(1.0, 1.0));
    return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
}

float fbm(float2 p)
{
    float v = 0.0;
    v += 0.52 * vnoise(p);
    v += 0.28 * vnoise(p * 2.13 + 7.1);
    v += 0.14 * vnoise(p * 4.27 + 19.3);
    v += 0.06 * vnoise(p * 8.41 + 31.7);
    return v;
}

float4 sampleOld(float2 uv) { return oldTex.Sample(linSampler, saturate((uv - 0.5) * OldUvScale + 0.5)); }
float4 sampleNew(float2 uv) { return newTex.Sample(linSampler, saturate((uv - 0.5) * NewUvScale + 0.5)); }

float4 PSMain(VSOut inp) : SV_Target
{
    float2 uv = inp.uv;
    float p = saturate(Progress);
    float f = max(0.004, Feather);
    float k = max(0.1, Intensity);
    int mode = (int)(Mode + 0.5);

    if (mode == 0) // Circle (swww grow)
    {
        float2 d = (uv - Origin) * float2(Aspect, 1.0);
        float maxDist = length(float2(Aspect, 1.0)) + f * 2.0 + 0.08;
        float r = p * maxDist;
        float m = 1.0 - smoothstep(r - f, r + f, length(d));
        return lerp(sampleOld(uv), sampleNew(uv), m);
    }
    if (mode == 1) // Liquid Ripple
    {
        float2 delta = (uv - Origin) * float2(Aspect, 1.0);
        float dist = length(delta);
        float r = p * (length(float2(Aspect, 1.0)) + f * 2.0 + 0.10);
        float edge = dist - r;
        float band = exp(-(edge * edge) * (220.0 / k)) * sin(p * 3.14159265);
        float2 dir = dist > 0.0001 ? normalize(delta) : float2(0.0, 0.0);
        float2 off = dir * band * (0.020 * k) / float2(Aspect, 1.0);
        float m = 1.0 - smoothstep(r - f, r + f, dist);
        float4 res = lerp(sampleOld(uv - off), sampleNew(uv + off), m);
        res.rgb += band * 0.06 * k;
        return float4(saturate(res.rgb), 1.0);
    }
    if (mode == 2) // Wave
    {
        float amp = 0.045 * k;
        float wave = sin(uv.y * (8.5 + k * 2.0) + p * 8.0) * amp * sin(p * 3.14159265);
        float pad = f + amp + 0.02;
        float edge = p * (1.0 + pad * 2.0) - pad + wave;
        float m = 1.0 - smoothstep(edge - f, edge + f, uv.x);
        return lerp(sampleOld(uv), sampleNew(uv), m);
    }
    if (mode == 3) // Diagonal Light Sweep
    {
        float proj = uv.x * 0.72 + uv.y * 0.28;
        float pad = f + 0.02;
        float edge = p * (1.0 + pad * 2.0) - pad;
        float m = 1.0 - smoothstep(edge - f, edge + f, proj);
        float sheen = exp(-pow((proj - edge) / (f * 1.4), 2.0)) * sin(p * 3.14159265) * 0.07 * k;
        float4 res = lerp(sampleOld(uv), sampleNew(uv), m);
        res.rgb += sheen;
        return float4(saturate(res.rgb), 1.0);
    }
    if (mode == 4) // Horizontal Wipe
    {
        float pad = f + 0.02;
        float edge = p * (1.0 + pad * 2.0) - pad;
        float m = 1.0 - smoothstep(edge - f, edge + f, uv.x);
        return lerp(sampleOld(uv), sampleNew(uv), m);
    }
    if (mode == 5) // Vertical Curtain
    {
        float pad = f + 0.02;
        float edge = p * (1.0 + pad * 2.0) - pad;
        float m = 1.0 - smoothstep(edge - f, edge + f, uv.y);
        return lerp(sampleOld(uv), sampleNew(uv), m);
    }
    if (mode == 6) // Cinematic Zoom
    {
        float zNew = lerp(1.0 + 0.05 * k, 1.0, p);
        float zOld = lerp(1.0, 1.0 - 0.03 * k, p);
        return lerp(sampleOld((uv - 0.5) / zOld + 0.5), sampleNew((uv - 0.5) / zNew + 0.5), p);
    }
    if (mode == 7) // Cinema Blinds
    {
        float slats = floor(6.0 + 6.0 * k);
        float localX = frac(uv.x * slats);
        float stagger = floor(uv.x * slats) / slats * 0.35;
        float localP = saturate(p * 1.35 - stagger);
        float sf = max(0.02, f * 2.0);
        float m = 1.0 - smoothstep(localP * (1.0 + sf) - sf, localP * (1.0 + sf), localX);
        return lerp(sampleOld(uv), sampleNew(uv), m);
    }
    if (mode == 8) // Mosaic Pixelate
    {
        float pulse = sin(p * 3.14159265);
        float blocks = lerp(260.0, max(16.0, 42.0 / k), pulse);
        float2 grid = float2(blocks * Aspect, blocks);
        float2 pUv = (floor(uv * grid) + 0.5) / grid;
        return lerp(sampleOld(pUv), sampleNew(pUv), smoothstep(0.15, 0.85, p));
    }
    if (mode == 9) // Cyberpunk Glitch RGB Split
    {
        float pulse = sin(p * 3.14159265);
        float band = floor(uv.y * 30.0);
        float rnd = frac(sin(band * 91.7 + floor(p * 16.0) * 17.3) * 43758.5453) - 0.5;
        float shift = rnd * 0.07 * k * pulse;
        float ca = 0.014 * k * pulse;
        float3 cOld = float3(sampleOld(uv + float2(shift + ca, 0)).r, sampleOld(uv + float2(shift, 0)).g, sampleOld(uv + float2(shift - ca, 0)).b);
        float3 cNew = float3(sampleNew(uv + float2(-shift + ca, 0)).r, sampleNew(uv + float2(-shift, 0)).g, sampleNew(uv + float2(-shift - ca, 0)).b);
        float slice = step(frac(sin(band * 43.1) * 9182.3) * 0.55, p * 1.15 - 0.08);
        return float4(lerp(cOld, cNew, saturate(lerp(slice, p, 0.45))), 1.0);
    }
    if (mode == 10) // Vortex Swirl
    {
        float pulse = sin(p * 3.14159265);
        float2 d = (uv - Origin) * float2(Aspect, 1.0);
        float twist = exp(-length(d) * 1.45) * pulse * 2.5 * k;
        float s = sin(twist), c = cos(twist);
        float2 swUv = Origin + float2(d.x * c - d.y * s, d.x * s + d.y * c) / float2(Aspect, 1.0);
        return lerp(sampleOld(swUv), sampleNew(swUv), smoothstep(0.08, 0.92, p));
    }
    if (mode == 11) // Radar Radial
    {
        float2 d = (uv - Origin) * float2(Aspect, 1.0);
        float angle = (atan2(d.y, d.x) + 3.14159265) / 6.2831853;
        float pad = f * 1.2 + 0.02;
        float edge = p * (1.0 + pad * 2.0) - pad;
        float m = 1.0 - smoothstep(edge - f, edge + f, angle);
        return lerp(sampleOld(uv), sampleNew(uv), m);
    }
    if (mode == 12) // Crystal Diamond
    {
        float2 d = abs((uv - Origin) * float2(Aspect, 1.0));
        float r = p * ((Aspect + 1.0) + f * 2.0 + 0.1);
        float m = 1.0 - smoothstep(r - f, r + f, d.x + d.y);
        return lerp(sampleOld(uv), sampleNew(uv), m);
    }
    if (mode == 13) // Center Split Curtain
    {
        float dist = abs(uv.x - 0.5) * 2.0;
        float pad = f + 0.02;
        float edge = p * (1.0 + pad * 2.0) - pad;
        float m = 1.0 - smoothstep(edge - f, edge + f, dist);
        float seam = exp(-pow((dist - edge) / (f * 1.4), 2.0)) * sin(p * 3.14159265) * 0.08 * k;
        float4 res = lerp(sampleOld(uv), sampleNew(uv), m);
        res.rgb += seam;
        return float4(saturate(res.rgb), 1.0);
    }
    if (mode == 14) // Burn (Fire & Glowing Embers)
    {
        float n = fbm(uv * float2(Aspect * 4.5, 4.5));
        float radial = length((uv - Origin) * float2(Aspect, 1.0)) / length(float2(Aspect, 1.0));
        float field = lerp(radial, n, 0.52);
        float threshold = p * 1.32 - 0.16;
        float burned = 1.0 - smoothstep(threshold - 0.05, threshold + 0.05, field);
        float charEdge = exp(-pow((field - threshold) / (0.048 * k), 2.0)) * sin(p * 3.14159265);
        float hotCore = exp(-pow((field - threshold + 0.015) / (0.020 * k), 2.0)) * sin(p * 3.14159265);
        float4 cOld = sampleOld(uv);
        cOld.rgb *= (1.0 - charEdge * 0.70);
        float4 res = lerp(cOld, sampleNew(uv), burned);
        res.rgb += float3(1.0, 0.36, 0.05) * charEdge * 1.25 * k;
        res.rgb += float3(1.0, 0.92, 0.55) * hotCore * 1.15 * k;
        return float4(saturate(res.rgb), 1.0);
    }
    if (mode == 15) // Freeze (Crystalline Frost & Thaw)
    {
        float n = fbm(uv * float2(Aspect * 6.5, 6.5));
        float radial = length((uv - Origin) * float2(Aspect, 1.0)) / length(float2(Aspect, 1.0));
        float field = lerp(radial, n, 0.45);
        float frostWave = sin(p * 3.14159265);
        float iceMask = exp(-pow((field - p * 1.25 + 0.12) / (0.11 * k), 2.0)) * frostWave;
        float reveal = 1.0 - smoothstep(p * 1.26 - 0.18, p * 1.26 - 0.06, field);
        float2 refractOff = (float2(n, vnoise(uv * 11.0)) - 0.5) * 0.018 * iceMask * k;
        float4 res = lerp(sampleOld(uv + refractOff), sampleNew(uv - refractOff), reveal);
        res.rgb = lerp(res.rgb, float3(0.74, 0.93, 1.0), saturate(iceMask * 0.65));
        return float4(res.rgb, 1.0);
    }
    if (mode == 16) // Hyperspace Warp
    {
        float2 d = uv - Origin;
        float pulse = sin(p * 3.14159265);
        float4 cOld = 0.5 * sampleOld(Origin + d / (1.0 + pulse * 0.38 * k))
                    + 0.5 * sampleOld(Origin + d / (1.0 + pulse * 0.18 * k));
        float4 cNew = 0.5 * sampleNew(Origin + d * lerp(1.36, 1.0, p))
                    + 0.5 * sampleNew(Origin + d * lerp(1.16, 1.0, p));
        float4 res = lerp(cOld, cNew, smoothstep(0.30, 0.70, p));
        res.rgb += float3(0.78, 0.90, 1.0) * pow(pulse, 3.0) * 0.45 * k;
        return float4(saturate(res.rgb), 1.0);
    }
    // 17: Breathe
    {
        float pulse = sin(p * 3.14159265);
        float zoom = 1.0 + pulse * 0.03 * k;
        float2 u = (uv - 0.5) / zoom + 0.5;
        float4 cOld = sampleOld(u);
        float4 cNew = sampleNew(u);
        float lOld = dot(cOld.rgb, float3(0.299, 0.587, 0.114));
        float lNew = dot(cNew.rgb, float3(0.299, 0.587, 0.114));
        cOld.rgb = lerp(cOld.rgb, lOld.xxx, pulse * 0.74);
        cNew.rgb = lerp(cNew.rgb, lNew.xxx, pulse * 0.45);
        float4 res = lerp(cOld, cNew, smoothstep(0.12, 0.88, p));
        res.rgb += pulse * 0.06 * k;
        return float4(saturate(res.rgb), 1.0);
    }
}
"#;

/// Direct3D 11 + DirectComposition Premultiplied-Alpha Floating Card & Full-Screen Radial Fan SDF Shader (ps_5_0).
/// Supports crisp sharp/rounded rects, Hexagons, Circles, Full-Screen Radial Pie Wedges + Right-Edge Dial Hub,
/// 3D perspective Coverflow + floor reflections, Tunnel perspective corridor lines, and Liquid kinetic RGB split!
pub const PICKER_CARD_HLSL: &str = r#"
Texture2D cardTex : register(t0);
SamplerState linSampler : register(s0);

cbuffer CardCB : register(b0)
{
    float2 ViewportSize;
    float2 CenterPx;
    float2 HalfSizePx;
    float2 UvScale;

    float RotationRad;
    float SkewX;
    float TiltY;       // 3D hardware perspective foreshortening (Coverflow / Tunnel / Deck)
    float CornerRadPx;

    float Opacity;
    float BorderPx;
    float GlowStrength;
    float ShapeKind;   // 0=Rect, 1=Hexagon, 2=Circle, 3=FullScreenRadialWedge

    float4 BorderColor;

    // Radial Fan & Full-Screen Tunnel Parameters
    float2 WedgePivotPx;   // (W, H*0.5) right-edge dial center
    float  WedgeCenterRad; // Angle of this wedge center (around PI = pointing left)
    float  WedgeHalfRad;   // Half angular width of this wedge

    float  HubRadiusPx;    // Dial hub radius on right edge (e.g. 92px)
    float  PassMode;       // 0=Card/Wedge, 1=Backdrop/TunnelLines, 2=RadialDialHub
    float  Velocity;       // Signed scroll velocity for Liquid RGB split
    float  DepthDim;       // Brightness multiplier for calm eye-friendly depth

    float  RgbSplit;       // Liquid kinetic RGB split factor
    float  ShadowStrength; // Soft GPU drop shadow
    float  FlipV;          // 1.0 = vertical mirror floor reflection (Coverflow)
    float  TunnelMode;     // 1.0 = draw crisp 3D corridor perspective lines in Pass 1
};

struct VSOut
{
    float4 pos     : SV_Position;
    float2 localPx : TEXCOORD0;
};

VSOut VSMain(uint id : SV_VertexID)
{
    float2 corner = float2((id == 1 || id == 3) ? 1.0 : -1.0, (id == 2 || id == 3) ? 1.0 : -1.0);
    if (PassMode > 0.5 || ShapeKind > 2.5)
    {
        VSOut fs;
        fs.pos = float4(corner.x, -corner.y, 0.0, 1.0);
        fs.localPx = float2(0.0, 0.0);
        return fs;
    }

    float pad = 28.0;
    float2 lp = corner * (HalfSizePx + pad);

    // True hardware 3D perspective projection for Coverflow / Tunnel / Deck!
    float perspScaleY = clamp(1.0 + corner.x * TiltY * 0.17, 0.65, 1.42);
    float perspW = 1.0 / perspScaleY;
    float2 tp = float2(lp.x + lp.y * SkewX, lp.y * perspScaleY);
    float s = sin(RotationRad);
    float c = cos(RotationRad);
    float2 rp = float2(tp.x * c - tp.y * s, tp.x * s + tp.y * c);
    float2 sp = CenterPx + rp;

    VSOut o;
    float2 ndc = (sp / ViewportSize) * 2.0 - 1.0;
    o.pos = float4(ndc.x * perspW, -ndc.y * perspW, 0.0, perspW);
    o.localPx = lp;
    return o;
}

float sdRoundBox(float2 p, float2 b, float r)
{
    float2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float sdHexagon(float2 p, float r)
{
    const float3 k = float3(-0.866025404, 0.5, 0.577350269);
    p = abs(p);
    p -= 2.0 * min(dot(k.xy, p), 0.0) * k.xy;
    p -= float2(clamp(p.x, -k.z * r, k.z * r), r);
    return length(p) * sign(p.y);
}

float4 PSMain(VSOut inp) : SV_Target
{
    float2 screenPx = inp.pos.xy;

    // Pass 1: Optional subtle dim backdrop (0.0 on Orbit/Cards/Slant/Coverflow/Liquid -> 100% pure live desktop!)
    if (PassMode > 0.5 && PassMode < 1.5)
    {
        float2 nuv = screenPx / ViewportSize - 0.5;
        float vig = 1.0 + dot(nuv, nuv) * 0.50;
        float a = saturate(Opacity * vig);
        float3 col = float3(0.016, 0.020, 0.032);

        // Crisp 3D Tunnel corridor perspective guide lines (matching Tunnel preview!)
        if (TunnelMode > 0.5)
        {
            float2 dp = abs(screenPx - CenterPx);
            float2 boxHalf = HalfSizePx;
            float2 cornerDir = normalize(ViewportSize * 0.5 - boxHalf);
            float2 rel = dp - boxHalf;
            float lineD = abs(rel.x * cornerDir.y - rel.y * cornerDir.x);
            float outsideBox = step(0.0, max(rel.x, rel.y));
            float diagLine = (1.0 - smoothstep(0.0, 1.8, lineD)) * outsideBox * 0.24;
            float innerRectD = abs(sdRoundBox(screenPx - CenterPx, boxHalf + 10.0, 6.0));
            float rectLine = (1.0 - smoothstep(0.0, 1.5, innerRectD)) * 0.14;
            float l = max(diagLine, rectLine);
            col = lerp(col, float3(0.85, 0.88, 0.96), saturate(l * 2.2));
            a = saturate(max(a, l * 0.85));
        }

        if (a <= 0.001) discard;
        return float4(col * a, a);
    }

    // Pass 2: Full-Screen Radial Fan Right-Edge Circular Dial Hub with crisp degree ticks!
    if (PassMode >= 1.5)
    {
        float2 v = screenPx - WedgePivotPx;
        float r = length(v);
        float dHub = r - HubRadiusPx;
        float fill = 1.0 - smoothstep(-1.0, 1.0, dHub);
        float rim = (1.0 - smoothstep(0.0, 1.6, abs(dHub))) * 0.72;

        // Subtle radial tick marks around the outside of the circular dial!
        float ang = atan2(v.y, v.x);
        float tickWave = abs(sin(ang * 36.0));
        float tickMask = smoothstep(0.96, 0.995, tickWave)
                       * smoothstep(HubRadiusPx + 2.0, HubRadiusPx + 4.0, r)
                       * (1.0 - smoothstep(HubRadiusPx + 11.0, HubRadiusPx + 13.0, r)) * 0.36;

        float shadow = exp(-max(dHub, 0.0) * 0.08) * 0.50 * (1.0 - fill);
        float3 col = float3(0.055, 0.060, 0.085);
        col = lerp(col, float3(0.92, 0.94, 1.0), saturate(rim + tickMask));
        float a = saturate(max(fill * 0.92, max(rim, max(tickMask, shadow)))) * Opacity;
        if (a <= 0.002) discard;
        return float4(col * a, a);
    }

    // Pass 0 with ShapeKind == 3: FULL-SCREEN RADIAL PIE WEDGE!
    if (ShapeKind > 2.5)
    {
        float2 v = screenPx - WedgePivotPx;
        float r = length(v);
        if (r < HubRadiusPx - 2.0) discard;

        float ang = atan2(v.y, v.x);
        float rel = atan2(sin(ang - WedgeCenterRad), cos(ang - WedgeCenterRad));
        float dEdge = (abs(rel) - WedgeHalfRad) * r;
        float dHub = HubRadiusPx - r;
        float d = max(dEdge, dHub);

        float fillMask = 1.0 - smoothstep(-0.85, 0.85, d);
        if (fillMask <= 0.001) discard;

        // Crisp 1.4px clean white radial divider edges between wedges
        float dividerLine = (1.0 - smoothstep(0.0, 1.45, abs(dEdge))) * step(-1.5, dEdge) * step(dHub, 0.0);

        // Anchor wallpaper cleanly across the full screen (UniformToFill!)
        float2 rawUv = screenPx / ViewportSize;
        float2 texUv = (rawUv - 0.5) * UvScale + 0.5;
        float3 texCol = cardTex.Sample(linSampler, saturate(texUv)).rgb * DepthDim;

        // Subtle inner edge vignette near the dial for luxury depth
        float hubShade = smoothstep(HubRadiusPx, HubRadiusPx + 70.0, r);
        texCol *= lerp(0.76, 1.0, hubShade);

        float3 col = lerp(texCol, float3(0.94, 0.96, 1.0), dividerLine * 0.68);
        float a = saturate(fillMask) * Opacity;
        return float4(col * a, a);
    }

    // Pass 0: Individual Floating GPU Card (Orbit, Cards, Slant, Coverflow, Liquid, Fan, Strip, Deck, Flow, Hex, Spiral, Fisheye, Tunnel)
    float2 lp = inp.localPx;
    float d;
    float dShadow;
    float2 shLp = lp - float2(0.0, 10.0);

    if (ShapeKind > 1.5) // Circle (Spiral)
    {
        float r = min(HalfSizePx.x, HalfSizePx.y);
        d = length(lp) - r;
        dShadow = length(shLp) - r;
    }
    else if (ShapeKind > 0.5) // Pointy-top Hexagon
    {
        float r = min(HalfSizePx.x, HalfSizePx.y) * 0.89;
        d = sdHexagon(float2(lp.y, lp.x), r);
        dShadow = sdHexagon(float2(shLp.y, shLp.x), r);
    }
    else // Sharp or Rounded Rectangle
    {
        float cr = min(CornerRadPx, min(HalfSizePx.x, HalfSizePx.y));
        d = sdRoundBox(lp, HalfSizePx, cr);
        dShadow = sdRoundBox(shLp, HalfSizePx, cr);
    }

    float fillMask = 1.0 - smoothstep(-0.75, 0.75, d);
    float shadowMask = exp(-max(dShadow, 0.0) * 0.095) * ShadowStrength * (1.0 - fillMask);
    float borderMask = BorderPx > 0.05
        ? (1.0 - smoothstep(-0.75, 0.75, abs(d + BorderPx * 0.5) - BorderPx * 0.5))
        : 0.0;
    float outerGlow = GlowStrength > 0.005
        ? (exp(-max(d, 0.0) * 0.13) * GlowStrength * (1.0 - fillMask))
        : 0.0;

    float2 rawUv = (lp / (HalfSizePx * 2.0)) + 0.5;
    float reflFade = 1.0;
    if (FlipV > 0.5)
    {
        // Coverflow subtle floor mirror reflection!
        reflFade = pow(saturate(1.0 - rawUv.y * 1.45), 2.1) * 0.34;
        rawUv.y = 1.0 - rawUv.y;
    }
    float2 texUv = (rawUv - 0.5) * UvScale + 0.5;

    float3 texCol;
    if (RgbSplit > 0.0005)
    {
        float sp = clamp(Velocity * 0.0018 * RgbSplit, -0.025, 0.025);
        texCol.r = cardTex.Sample(linSampler, saturate(texUv + float2(sp, 0.0))).r;
        texCol.g = cardTex.Sample(linSampler, saturate(texUv)).g;
        texCol.b = cardTex.Sample(linSampler, saturate(texUv - float2(sp, 0.0))).b;
    }
    else
    {
        texCol = cardTex.Sample(linSampler, saturate(texUv)).rgb;
    }

    texCol *= DepthDim;

    float3 col = lerp(texCol, BorderColor.rgb, saturate(borderMask * BorderColor.a));
    float extAlpha = max(shadowMask, max(borderMask * BorderColor.a, outerGlow));
    float totalAlpha = saturate(max(fillMask, extAlpha)) * Opacity * reflFade;

    if (fillMask < 0.01)
    {
        float glowW = saturate((outerGlow + borderMask * BorderColor.a) / max(extAlpha, 0.0001));
        col = lerp(float3(0.0, 0.0, 0.015), BorderColor.rgb, glowW);
    }

    if (totalAlpha <= 0.001) discard;
    return float4(col * totalAlpha, totalAlpha);
}
"#;
