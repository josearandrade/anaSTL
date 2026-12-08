struct Cena {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> cena: Cena;
@group(1) @binding(0) var profundidade_original: texture_depth_2d;

struct Saida {
    @builtin(position) posicao: vec4<f32>,
    @location(0) @interpolate(flat) normal: vec3<f32>,
};

@vertex
fn vertice(@location(0) posicao: vec3<f32>, @location(1) normal: vec4<f32>) -> Saida {
    return Saida(cena.view_proj * vec4<f32>(posicao, 1.0), normal.xyz);
}

fn iluminar(entrada: Saida, sombra: vec3<f32>, iluminado: vec3<f32>) -> vec4<f32> {
    let luz = normalize(vec3<f32>(-0.42, -0.72, 0.70));
    let normal = entrada.normal * inverseSqrt(max(dot(entrada.normal, entrada.normal), 0.0001));
    let difusa = max(dot(normal, luz), 0.0);
    return vec4<f32>(mix(sombra, iluminado, difusa), 1.0);
}

fn cor_da_malha(entrada: Saida) -> vec4<f32> {
    return iluminar(entrada, vec3<f32>(0.34, 0.40, 0.46), vec3<f32>(0.94, 0.91, 0.83));
}

@fragment
fn fragmento(entrada: Saida) -> @location(0) vec4<f32> {
    return cor_da_malha(entrada);
}

@fragment
fn fragmento_com_destaque(entrada: Saida) -> @location(0) vec4<f32> {
    let original = textureLoad(profundidade_original, vec2<i32>(entrada.posicao.xy), 0);
    // The orthographic camera maps 849 mm to the depth range.
    let mudanca_mm = (original - entrada.posicao.z) * 849.0;
    let peso = smoothstep(0.05, 1.5, mudanca_mm);
    let laranja = iluminar(entrada, vec3<f32>(0.52, 0.23, 0.09), vec3<f32>(1.0, 0.70, 0.33));
    return mix(cor_da_malha(entrada), laranja, peso);
}
