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

/// Direct3D 11 HLSL Shader Model 5.0 (vs_5_0 + ps_5_0) for full-screen & unified card-origin
/// GPU wallpaper transitions.
/// Modes: 0=Circle, 1=Ripple, 2=Wave, 3=Diagonal, 4=Zoom, 5=Burn, 6=Expand, 7=Crossfade.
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
    float HasCard;         // 1.0 when starting directly from a selected Picker card

    float2 CardCenterUv;   // Selected card center in full-monitor UV (0..1)
    float2 CardHalfUv;     // Selected card half-size in full-monitor UV

    float CardSkewX;
    float CardRotRad;
    float CardRadUv;       // Corner radius in UV-height units
    float AlphaMaskOnly;   // 0.0 = opaque desktop (old->new), 1.0 = premultiplied Picker work-area layer

    float2 SubRectOriginUv; // Work-area origin inside full monitor UV (0,0 on desktop layer)
    float2 SubRectSizeUv;   // Work-area size inside full monitor UV (1,1 on desktop layer)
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

float sdRoundBox2(float2 p, float2 b, float r)
{
    float rr = min(r, min(b.x, b.y));
    float2 q = abs(p) - b + rr;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - rr;
}

float4 sampleOld(float2 uv) { return oldTex.Sample(linSampler, saturate((uv - 0.5) * OldUvScale + 0.5)); }
float4 sampleNew(float2 uv) { return newTex.Sample(linSampler, saturate((uv - 0.5) * NewUvScale + 0.5)); }

// Samples the new wallpaper cropped smoothly from the exact card aspect ratio at p=0
// to the full monitor UniformToFill crop at p=1 (never stretched!).
float4 sampleCardCroppedNew(float2 uv, float2 boxCenter, float2 boxHalf, float skewX, float rotRad, float p)
{
    float2 rel = uv - boxCenter;
    // Invert rotation & skew in aspect-corrected space
    float2 relA = float2(rel.x * Aspect, rel.y);
    float s = sin(-rotRad);
    float c = cos(-rotRad);
    float2 unrot = float2(relA.x * c - relA.y * s, relA.x * s + relA.y * c);
    float2 unskew = float2(unrot.x - unrot.y * skewX, unrot.y);
    float2 localUv = float2(unskew.x / max(boxHalf.x * Aspect * 2.0, 0.001), unskew.y / max(boxHalf.y * 2.0, 0.001)) + 0.5;

    float boxAspect = (boxHalf.x * Aspect) / max(boxHalf.y, 0.001);
    float imgAspect = (NewUvScale.y / max(NewUvScale.x, 0.001)) * Aspect;
    float2 cropScale = (imgAspect > boxAspect)
        ? float2(boxAspect / max(imgAspect, 0.001), 1.0)
        : float2(1.0, imgAspect / max(boxAspect, 0.001));
    float2 cardTexUv = saturate((localUv - 0.5) * cropScale + 0.5);
    float2 fullTexUv = saturate((uv - 0.5) * NewUvScale + 0.5);
    // Blend seamlessly into full monitor UV as the card fills the screen
    float blendFull = smoothstep(0.62, 1.0, p);
    return newTex.Sample(linSampler, lerp(cardTexUv, fullTexUv, blendFull));
}

// Signed distance in aspect-corrected UV units to the selected card (negative inside, 0 on border).
float cardSdf(float2 uv, float2 boxCenter, float2 boxHalf, float skewX, float rotRad, float radUv)
{
    float2 rel = uv - boxCenter;
    float2 relA = float2(rel.x * Aspect, rel.y);
    float s = sin(-rotRad);
    float c = cos(-rotRad);
    float2 unrot = float2(relA.x * c - relA.y * s, relA.x * s + relA.y * c);
    float2 unskew = float2(unrot.x - unrot.y * skewX, unrot.y);
    return sdRoundBox2(unskew, float2(boxHalf.x * Aspect, boxHalf.y), radUv);
}

float4 finishPixel(float4 cOld, float3 newRgb, float mask, float overlayOpacity)
{
    float m = saturate(mask);
    if (AlphaMaskOnly > 1.5)
    {
        // True Live Reveal Cutout (Wallpaper Engine): draws `cOld` and cuts it away to transparent
        // as `m` goes 0 -> 1, revealing the live 16:9 Wallpaper Engine scene right underneath!
        float a = saturate((1.0 - m) * overlayOpacity);
        if (a <= 0.001) discard;
        return float4(saturate(cOld.rgb) * a, a);
    }
    if (AlphaMaskOnly > 0.5)
    {
        float a = saturate(m * overlayOpacity);
        if (a <= 0.001) discard;
        return float4(saturate(newRgb) * a, a);
    }
    return float4(saturate(lerp(cOld.rgb, newRgb, m)), 1.0);
}

float4 PSMain(VSOut inp) : SV_Target
{
    // Map local viewport UV into full-monitor UV so work-area Picker & full-monitor Progman
    // align pixel-for-pixel at the taskbar edge!
    float2 uv = SubRectOriginUv + inp.uv * SubRectSizeUv;
    float p = saturate(Progress);
    float f = max(0.004, Feather);
    float k = max(0.1, Intensity);
    int mode = (int)(Mode + 0.5);

    if (mode == 7) // Pure smooth crossfade (secondary monitors & Reduce Motion)
    {
        float4 cOld = sampleOld(uv);
        float4 cNew = sampleNew(uv);
        return finishPixel(cOld, cNew.rgb, p, k);
    }

    // ---- UNIFIED CARD-ORIGIN & PICKER TRANSITIONS (HasCard > 0.5) ----
    // Only Expand (6) and Zoom (4) scale/zoom the image; Circle, Ripple, Wave, Diagonal, and Burn
    // reveal the new wallpaper in place at true 1:1 full-monitor scale with unmistakable geometry!
    if (HasCard > 0.5)
    {
        float2 curCenter = lerp(CardCenterUv, float2(0.5, 0.5), p);
        float2 curHalf   = lerp(CardHalfUv, float2(0.5, 0.5), p);
        float curSkew    = CardSkewX * (1.0 - p);
        float curRot     = CardRotRad * (1.0 - p);
        float curRad     = CardRadUv * (1.0 - p);
        float4 cOld      = (AlphaMaskOnly > 0.5) ? float4(0.0, 0.0, 0.0, 0.0) : sampleOld(uv);
        float maxDiag    = length(float2(Aspect, 1.0)) + f * 2.5 + 0.14;
        float waveEnv    = sin(p * 3.14159265);

        if (mode == 6) // Expand: calm card rect morph -> full monitor (aspect-cropped, never stretched)
        {
            float d = cardSdf(uv, curCenter, curHalf, curSkew, curRot, curRad);
            float aa = max(0.0014, f * 0.03);
            float m = 1.0 - smoothstep(-aa, aa, d);
            float4 cNew = sampleCardCroppedNew(uv, curCenter, curHalf, curSkew, curRot, p);
            return finishPixel(cOld, cNew.rgb, m, k);
        }

        if (mode == 4) // Zoom: dramatic cinematic depth zoom punch from card center
        {
            float zNew = lerp(1.22, 1.0, p);
            float zOld = lerp(1.0, 0.88, p);
            float2 zUvNew = (uv - CardCenterUv) / zNew + CardCenterUv;
            float2 zUvOld = (uv - 0.5) / zOld + 0.5;
            float d = cardSdf(uv, curCenter, curHalf, curSkew, curRot, curRad);
            float edgeF = lerp(0.004, f * 0.9, smoothstep(0.0, 0.35, p));
            float m = 1.0 - smoothstep(-edgeF, edgeF, d);
            float4 cNewZ = sampleNew(zUvNew);
            float4 cOldZ = (AlphaMaskOnly > 0.5) ? cOld : sampleOld(zUvOld);
            return finishPixel(cOldZ, cNewZ.rgb, m, k);
        }

        // True full-screen 1:1 new wallpaper (NO zoom!) for Circle, Ripple, Wave, Diagonal, and Burn.
        float4 cNewFull = sampleNew(uv);
        float2 deltaA = (uv - CardCenterUv) * float2(Aspect, 1.0);
        float distC = length(deltaA);
        float cardInitR = min(CardHalfUv.x * Aspect, CardHalfUv.y) * 0.55;

        if (mode == 0) // Circle: pure razor-clean circular iris blooming outward from card center
        {
            float r = lerp(cardInitR, maxDiag, p);
            float edge = distC - r;
            float edgeF = lerp(0.004, f * 0.95, smoothstep(0.0, 0.25, p));
            float m = 1.0 - smoothstep(-edgeF, edgeF, edge);
            float rim = exp(-pow(edge / 0.012, 2.0)) * waveEnv * 0.14;
            return finishPixel(cOld, cNewFull.rgb + rim, m, k);
        }

        if (mode == 1) // Ripple: 3 vivid liquid shockwave rings with real glass refraction from card center
        {
            float r = lerp(cardInitR, maxDiag + 0.12, p);
            float edge = distC - r;
            float ring1 = exp(-pow(edge / 0.036, 2.0)) * waveEnv;
            float ring2 = exp(-pow((edge + 0.085) / 0.028, 2.0)) * waveEnv * 0.65;
            float ring3 = exp(-pow((edge + 0.160) / 0.024, 2.0)) * waveEnv * 0.35;
            float rippleSum = ring1 + ring2 + ring3;
            float2 dir = distC > 0.0001 ? (deltaA / distC) : float2(0.0, 0.0);
            float2 off = dir * rippleSum * 0.048 / float2(Aspect, 1.0);
            float edgeF = lerp(0.006, f * 1.1, smoothstep(0.0, 0.20, p));
            float m = 1.0 - smoothstep(-edgeF, edgeF, edge);
            float4 cNewR = sampleNew(uv + off);
            float4 cOldR = (AlphaMaskOnly > 0.5) ? cOld : sampleOld(uv - off);
            float3 caustic = float3(0.85, 0.93, 1.0) * (ring1 * 0.20 + ring2 * 0.12 + ring3 * 0.06);
            return finishPixel(cOldR, cNewR.rgb + caustic, m, k);
        }

        if (mode == 2) // Wave: sweeping S-curve liquid wave curtain rolling across the entire monitor
        {
            float amp = 0.115 * waveEnv;
            float w = (sin(uv.y * 7.5 + p * 8.5) * 0.68 + sin(uv.y * 15.0 - p * 11.0) * 0.32) * amp;
            float pad = f + 0.14;
            float front = p * (1.0 + pad * 2.0) - pad + w;
            float edge = uv.x - front;
            float edgeF = max(0.012, f * 1.15);
            float m = 1.0 - smoothstep(-edgeF, edgeF, edge);
            float crest = exp(-pow(edge / 0.028, 2.0)) * waveEnv * 0.22;
            float2 refractOff = float2(crest * 0.025, w * 0.06);
            float4 cNewW = sampleNew(uv + refractOff);
            return finishPixel(cOld, cNewW.rgb + float3(0.82, 0.92, 1.0) * crest, m, k);
        }

        if (mode == 3) // Diagonal: sharp 45-degree glass blade slicing cleanly across the screen
        {
            float proj = uv.x * 0.68 + uv.y * 0.32;
            float pad = f + 0.04;
            float front = p * (1.0 + pad * 2.0) - pad;
            float edge = proj - front;
            float edgeF = max(0.006, f * 0.75);
            float m = 1.0 - smoothstep(-edgeF, edgeF, edge);
            float blade = exp(-pow(edge / 0.018, 2.0)) * waveEnv * 0.28;
            return finishPixel(cOld, cNewFull.rgb + float3(0.92, 0.96, 1.0) * blade, m, k);
        }

        // 5: Burn — jagged organic volcanic fire burning outward from card center with roaring embers!
        {
            float n = fbm(uv * float2(Aspect * 5.2, 5.2) + float2(p * 0.6, -p * 0.4));
            float radial = distC / max(length(float2(Aspect, 1.0)), 0.001);
            float field = lerp(radial, n, 0.46);
            float threshold = p * 1.38 - 0.14;
            float diff = field - threshold;
            float burned = 1.0 - smoothstep(-0.045, 0.045, diff);
            float charEdge = exp(-pow(diff / 0.052, 2.0)) * waveEnv;
            float hotCore = exp(-pow((diff + 0.014) / 0.020, 2.0)) * waveEnv;
            float4 cOldB = cOld;
            cOldB.rgb *= (1.0 - charEdge * 0.78);
            float3 emberRgb = float3(1.0, 0.32, 0.04) * charEdge * 1.45 + float3(1.0, 0.94, 0.58) * hotCore * 1.35;
            if (AlphaMaskOnly > 0.5)
            {
                float glowA = saturate(max(burned, charEdge * 0.92 + hotCore));
                float3 col = lerp(emberRgb, cNewFull.rgb + emberRgb * 0.72, burned);
                float a = saturate(glowA * k);
                if (a <= 0.001) discard;
                return float4(saturate(col) * a, a);
            }
            float3 res = lerp(cOldB.rgb, cNewFull.rgb, burned) + emberRgb;
            return float4(saturate(res), 1.0);
        }
    }

    // ---- STANDALONE FULL-SCREEN MODES (e.g. Alt+Shift+W Random & Wallpaper Engine True Live Reveal) ----
    if (mode == 0) // Circle
    {
        float2 d = (uv - Origin) * float2(Aspect, 1.0);
        float maxDist = length(float2(Aspect, 1.0)) + f * 2.0 + 0.08;
        float r = p * (maxDist + f) - f;
        float m = 1.0 - smoothstep(r - f, r + f, length(d));
        float rim = exp(-pow((length(d) - r) / 0.012, 2.0)) * sin(p * 3.14159265) * 0.14;
        float4 cOld = sampleOld(uv);
        cOld.rgb += rim * (1.0 - m);
        return finishPixel(cOld, sampleNew(uv).rgb + rim, m, k);
    }
    if (mode == 1) // Ripple
    {
        float2 delta = (uv - Origin) * float2(Aspect, 1.0);
        float dist = length(delta);
        float maxDist = length(float2(Aspect, 1.0)) + f * 2.0 + 0.12;
        float r = p * (maxDist + f) - f;
        float edge = dist - r;
        float env = sin(p * 3.14159265);
        float ring1 = exp(-pow(edge / 0.036, 2.0)) * env;
        float ring2 = exp(-pow((edge + 0.085) / 0.028, 2.0)) * env * 0.60;
        float band = ring1 + ring2;
        float2 dir = dist > 0.0001 ? normalize(delta) : float2(0.0, 0.0);
        float2 off = dir * band * (0.042 * k) / float2(Aspect, 1.0);
        float m = 1.0 - smoothstep(r - f, r + f, dist);
        float4 cOld = sampleOld(uv - off);
        float4 cNew = sampleNew(uv + off);
        float3 caustic = float3(0.85, 0.93, 1.0) * (ring1 * 0.18 + ring2 * 0.10);
        cOld.rgb += caustic;
        return finishPixel(cOld, cNew.rgb + caustic, m, k);
    }
    if (mode == 2) // Wave
    {
        float env = sin(p * 3.14159265);
        float amp = 0.095 * k * env;
        float wave = (sin(uv.y * 7.5 + p * 8.5) * 0.68 + sin(uv.y * 15.0 - p * 11.0) * 0.32) * amp;
        float pad = f + 0.14;
        float edge = p * (1.0 + pad * 2.0) - pad + wave;
        float m = 1.0 - smoothstep(edge - f, edge + f, uv.x);
        float crest = exp(-pow((uv.x - edge) / 0.028, 2.0)) * env * 0.20;
        float4 cOld = sampleOld(uv);
        cOld.rgb += float3(0.82, 0.92, 1.0) * crest;
        return finishPixel(cOld, sampleNew(uv).rgb + float3(0.82, 0.92, 1.0) * crest, m, k);
    }
    if (mode == 3) // Diagonal
    {
        float proj = uv.x * 0.68 + uv.y * 0.32;
        float pad = f + 0.04;
        float edge = p * (1.0 + pad * 2.0) - pad;
        float m = 1.0 - smoothstep(edge - f, edge + f, proj);
        float sheen = exp(-pow((proj - edge) / 0.018, 2.0)) * sin(p * 3.14159265) * 0.24 * k;
        float4 cOld = sampleOld(uv);
        cOld.rgb += float3(0.92, 0.96, 1.0) * sheen;
        return finishPixel(cOld, sampleNew(uv).rgb + float3(0.92, 0.96, 1.0) * sheen, m, k);
    }
    if (mode == 4) // Zoom
    {
        float zNew = lerp(1.0 + 0.12 * k, 1.0, p);
        float zOld = lerp(1.0, 1.0 - 0.08 * k, p);
        return finishPixel(sampleOld((uv - 0.5) / zOld + 0.5), sampleNew((uv - 0.5) / zNew + 0.5).rgb, p, k);
    }
    if (mode == 6) // Expand standalone / WE live reveal
    {
        float aa = max(0.002, f * 0.16);
        if (AlphaMaskOnly > 1.5)
        {
            float2 halfCut = lerp(float2(-aa, -aa), float2(0.52, 0.52), p);
            float2 dCut = abs(uv - 0.5) - halfCut;
            float maskCut = (p <= 0.001) ? 0.0 : (1.0 - smoothstep(-aa, aa, max(dCut.x, dCut.y)));
            return finishPixel(sampleOld(uv), float3(0.0, 0.0, 0.0), maskCut, k);
        }
        float2 halfBox = lerp(float2(0.08, 0.14), float2(0.52, 0.52), p);
        float2 d = abs(uv - 0.5) - halfBox;
        float dist = max(d.x, d.y);
        float mask = 1.0 - smoothstep(-aa, aa, dist);
        float2 localUv = saturate((uv - (0.5 - halfBox)) / max(halfBox * 2.0, float2(0.001, 0.001)));
        float boxAspect = (halfBox.x * Aspect) / max(halfBox.y, 0.001);
        float imgAspect = (NewUvScale.y / max(NewUvScale.x, 0.001)) * Aspect;
        float2 cropScale = (imgAspect > boxAspect)
            ? float2(boxAspect / max(imgAspect, 0.001), 1.0)
            : float2(1.0, imgAspect / max(boxAspect, 0.001));
        float4 cNew = newTex.Sample(linSampler, saturate((localUv - 0.5) * cropScale + 0.5));
        return finishPixel(sampleOld(uv), cNew.rgb, mask, k);
    }
    // 5: Burn
    {
        float n = fbm(uv * float2(Aspect * 4.8, 4.8) + float2(p * 0.5, -p * 0.35));
        float radial = length((uv - Origin) * float2(Aspect, 1.0)) / length(float2(Aspect, 1.0));
        float field = lerp(radial, n, 0.48);
        float threshold = p * 1.36 - 0.15;
        float diff = field - threshold;
        float burned = 1.0 - smoothstep(-0.045, 0.045, diff);
        float env = sin(p * 3.14159265);
        float charEdge = exp(-pow(diff / 0.050, 2.0)) * env;
        float hotCore = exp(-pow((diff + 0.014) / 0.020, 2.0)) * env;
        float4 cOld = sampleOld(uv);
        cOld.rgb *= (1.0 - charEdge * 0.76);
        float3 emberRgb = float3(1.0, 0.34, 0.04) * charEdge * 1.40 + float3(1.0, 0.94, 0.58) * hotCore * 1.30;
        if (AlphaMaskOnly > 1.5)
        {
            float remain = 1.0 - burned;
            float a = saturate(max(remain, charEdge * 0.92 + hotCore));
            float3 col = lerp(emberRgb, cOld.rgb + emberRgb * 0.72, remain);
            if (a <= 0.001) discard;
            return float4(saturate(col) * a, a);
        }
        float4 res = lerp(cOld, sampleNew(uv), burned);
        res.rgb += emberRgb;
        return float4(saturate(res.rgb), 1.0);
    }
}
"#;

/// Direct3D 11 + DirectComposition Premultiplied-Alpha Floating Card & Backdrop Shader (ps_5_0).
/// Supports crisp rounded/slanted/perspective cards (Coverflow, Cards, Orbit) with soft drop shadow,
/// subtle hero border (no neon glow), and dimmed / cached-blurred wallpaper backdrop.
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
    float TiltY;
    float CornerRadPx;

    float Opacity;
    float BorderPx;
    float DepthDim;
    float ShadowStrength;

    float4 BorderColor;

    float PassMode;     // 0=Card, 1=DimBackdrop, 2=WallpaperBackdrop
    float BackdropDim;  // Dim veil strength over wallpaper backdrop
    float2 UvOffset;    // Card internal parallax shift or Span monitor UV offset

    float WpPosMode;    // 0=Fill/Stretch/Span (clamp), 1=Fit/Center (letterbox), 2=Tile (repeat)
    float2 LightPosNorm; // Normalized cursor offset [-1..1] inside selected card
    float SheenStrength; // Subtle mouse-follow specular sheen (0 when off/idle)
};

struct VSOut
{
    float4 pos     : SV_Position;
    float2 localPx : TEXCOORD0;
};

VSOut VSMain(uint id : SV_VertexID)
{
    float2 corner = float2((id == 1 || id == 3) ? 1.0 : -1.0, (id == 2 || id == 3) ? 1.0 : -1.0);
    if (PassMode > 0.5)
    {
        VSOut fs;
        fs.pos = float4(corner.x, -corner.y, 0.0, 1.0);
        fs.localPx = float2(0.0, 0.0);
        return fs;
    }

    float pad = 28.0;
    float2 lp = corner * (HalfSizePx + pad);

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

float4 PSMain(VSOut inp) : SV_Target
{
    float2 screenPx = inp.pos.xy;

    // Pass 1: Quiet dimmed transparent overlay (#0B0C0F) over live apps with gentle vignette
    if (PassMode > 0.5 && PassMode < 1.5)
    {
        float2 nuv = screenPx / ViewportSize - 0.5;
        float vig = 1.0 + dot(nuv, nuv) * 0.28;
        float a = saturate(Opacity * vig);
        float3 col = float3(0.043, 0.047, 0.059);
        if (a <= 0.001) discard;
        return float4(col * a, a);
    }

    // Pass 2: Full-monitor wallpaper backdrop matching Windows' IDesktopWallpaper::GetPosition()
    if (PassMode >= 1.5)
    {
        float2 rawUv = screenPx / ViewportSize;
        float2 texUv = (rawUv - 0.5) * UvScale + 0.5 + UvOffset;
        float3 baseBg = float3(0.043, 0.047, 0.059);
        float3 texCol = baseBg;

        if (WpPosMode > 1.5) // Tile
        {
            float2 tiledUv = frac(rawUv * UvScale + UvOffset);
            texCol = cardTex.Sample(linSampler, tiledUv).rgb;
        }
        else if (WpPosMode > 0.5) // Fit / Center (letterboxed outside [0,1])
        {
            if (texUv.x >= 0.0 && texUv.x <= 1.0 && texUv.y >= 0.0 && texUv.y <= 1.0)
            {
                texCol = cardTex.Sample(linSampler, texUv).rgb;
            }
        }
        else // Fill / Stretch / Span
        {
            texCol = cardTex.Sample(linSampler, saturate(texUv)).rgb;
        }

        float3 col = texCol;
        if (BackdropDim > 0.001)
        {
            float2 nuv = rawUv - 0.5;
            float vig = saturate(BackdropDim + dot(nuv, nuv) * 0.32);
            col = lerp(texCol, baseBg, vig);
        }
        float a = saturate(Opacity);
        if (a <= 0.001) discard;
        return float4(col * a, a);
    }

    // Pass 0: Floating Wallpaper Card (UniformToFill center-crop + parallax, rounded corners, subtle border)
    float2 lp = inp.localPx;
    float cr = min(CornerRadPx, min(HalfSizePx.x, HalfSizePx.y));
    float d = sdRoundBox(lp, HalfSizePx, cr);
    float dShadow = sdRoundBox(lp - float2(0.0, 10.0), HalfSizePx, cr);

    float fillMask = 1.0 - smoothstep(-0.75, 0.75, d);
    float shadowMask = exp(-max(dShadow, 0.0) * 0.095) * ShadowStrength * (1.0 - fillMask);
    float borderMask = BorderPx > 0.05
        ? (1.0 - smoothstep(-0.75, 0.75, abs(d + BorderPx * 0.5) - BorderPx * 0.5))
        : 0.0;

    float2 rawUv = (lp / (HalfSizePx * 2.0)) + 0.5;
    float2 texUv = (rawUv - 0.5) * UvScale + 0.5 + UvOffset;
    float3 texCol = cardTex.Sample(linSampler, saturate(texUv)).rgb * DepthDim;

    if (SheenStrength > 0.001)
    {
        float2 localNorm = lp / max(HalfSizePx, float2(1.0, 1.0));
        float2 dLight = localNorm - LightPosNorm;
        float spot = exp(-dot(dLight, dLight) * 2.15);
        float topCatch = (1.0 - smoothstep(0.0, 0.08, rawUv.y)) * 0.45;
        texCol = saturate(texCol + (spot + topCatch) * SheenStrength);
    }

    float3 col = lerp(texCol, BorderColor.rgb, saturate(borderMask * BorderColor.a));
    float extAlpha = max(shadowMask, borderMask * BorderColor.a);
    float totalAlpha = saturate(max(fillMask, extAlpha)) * Opacity;

    if (fillMask < 0.01)
    {
        float borderW = saturate((borderMask * BorderColor.a) / max(extAlpha, 0.0001));
        col = lerp(float3(0.0, 0.0, 0.012), BorderColor.rgb, borderW);
    }

    if (totalAlpha <= 0.001) discard;
    return float4(col * totalAlpha, totalAlpha);
}
"#;
