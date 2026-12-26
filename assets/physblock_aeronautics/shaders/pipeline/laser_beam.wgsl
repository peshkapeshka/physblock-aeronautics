// Луч лазера: uv.y — сила света по длине, uv.x от 0 до 1 — таяние последнего блока.
fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    let fade = 1.0 - clamp(input.uv.x, 0.0, 1.0);
    return vec4<f32>(input.color.rgb, input.color.a * input.uv.y * fade);
}
