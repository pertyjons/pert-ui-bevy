// The one material of the interface: lit solids and unlit pictures, with
// gradients and clips evaluated for each pixel. See `material.rs`.

import bevy_pbr::render::{
    pbr_types,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_vertex_output,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

@if(MATERIAL_OIT_ENABLED)
import bevy_core_pipeline::oit::draw::oit_draw;

struct Solid {
    color: vec4<f32>,
    // Left, top, right and bottom, as all places here from the middle of the
    // mesh with y down.
    clip: vec4<f32>,
    round_boxes: array<vec4<f32>, 2>,
    // From the upper left and clockwise. A cut corner has a negative size.
    round_corners: array<vec4<f32>, 2>,
    course: vec4<f32>,
    // Where a radial gradient begins, and the contrast of text.
    details: vec4<f32>,
    // Course and how it repeats, picture, rounds and alpha.
    kinds: vec4<u32>,
}

const COURSE_NONE = 0u;
const COURSE_LINEAR = 1u;
const COURSE_RADIAL = 2u;
const COURSE_MASK = 3u;
const COURSE_REPEATS = 4u;
const COURSE_REFLECTS = 8u;

const PICTURE_NONE = 0u;
const PICTURE_COVERAGE = 1u;
const PICTURE_PREMULTIPLIED = 2u;

const ALPHA_BLEND = 1u;
const ALPHA_CUT = 2u;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> solid: Solid;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var ramp: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var ramp_sampler: sampler;

// How far a place is outside a box with round or cut corners.
fn outside(at: vec2<f32>, box: vec4<f32>, corners: vec4<f32>) -> f32 {
    let half = (box.zw - box.xy) * 0.5;
    let from_middle = at - (box.xy + box.zw) * 0.5;
    let left = from_middle.x < 0.0;
    let upper = select(corners.y, corners.x, left);
    let lower = select(corners.z, corners.w, left);
    let corner = select(lower, upper, from_middle.y < 0.0);
    let past = abs(from_middle) - half;
    let into = past + abs(corner);
    if corner != 0.0 && all(into > vec2(0.0)) {
        let round = length(into) - corner;
        let cut = (into.x + into.y + corner) * 0.70710678;
        return select(cut, round, corner > 0.0);
    }
    return max(past.x, past.y);
}

fn along_course(at: vec2<f32>) -> f32 {
    let kind = solid.kinds.x & COURSE_MASK;
    let from_start = at - solid.course.xy;
    if kind == COURSE_LINEAR {
        let axis = solid.course.zw;
        return dot(from_start, axis) / max(dot(axis, axis), 1e-6);
    }
    if kind == COURSE_RADIAL {
        let begin = solid.details.x;
        return (length(from_start / solid.course.zw) - begin) / (1.0 - begin);
    }
    // A sweep. Turns run clockwise, since y is down.
    let turn = atan2(from_start.y, from_start.x) / 6.28318531 - solid.course.z;
    return fract(turn) / solid.course.w;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let at = in.uv_b;
    let pixel = max(length(fwidth(at)) * 0.7, 1e-5);
    var color = solid.color;

    if solid.kinds.x != COURSE_NONE {
        var place = along_course(at);
        if (solid.kinds.x & COURSE_REPEATS) != 0u {
            place = fract(place);
        } else if (solid.kinds.x & COURSE_REFLECTS) != 0u {
            place = 1.0 - abs(fract(place * 0.5) * 2.0 - 1.0);
        }
        color *= textureSampleLevel(ramp, ramp_sampler, vec2(saturate(place), 0.5), 0.0);
    }
    if solid.kinds.y != PICTURE_NONE {
        let texel = textureSample(picture, picture_sampler, in.uv);
        if solid.kinds.y == PICTURE_COVERAGE {
            let seen = texel.r;
            color.a *= saturate(seen + seen * (1.0 - seen) * solid.details.y);
        } else if solid.kinds.y == PICTURE_PREMULTIPLIED {
            color *= vec4(texel.rgb / max(texel.a, 1e-4), texel.a);
        } else {
            color *= vec4(texel.rgb, 1.0);
        }
    }

    var seen = 1.0;
    let box = solid.clip;
    let past = max(max(box.x - at.x, at.x - box.z), max(box.y - at.y, at.y - box.w));
    seen *= saturate(0.5 - past / pixel);
    for (var i = 0u; i < solid.kinds.z; i++) {
        let past = outside(at, solid.round_boxes[i], solid.round_corners[i]);
        seen *= saturate(0.5 - past / pixel);
    }
    color.a *= seen;
    var least = 0.02;
    // Without several samples for each pixel, a pixel is there or not.
@if(MAY_DISCARD)
    least = 0.5;
    if color.a <= 0.0 || (solid.kinds.w == ALPHA_CUT && seen < least) {
        discard;
    }

    var out: FragmentOutput;
    var pbr_input = pbr_input_from_vertex_output(in, is_front, false);
    pbr_input.material.base_color = color;
    pbr_input.material.perceptual_roughness = solid.details.z;
    pbr_input.material.reflectance = vec3(solid.details.w);
    if solid.kinds.w == ALPHA_BLEND {
        pbr_input.material.flags |= pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND;
    } else if solid.kinds.w == ALPHA_CUT {
        pbr_input.material.flags |= pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_ALPHA_TO_COVERAGE;
    }
    // Pictures keep their colors in any light, so that text stays readable.
    if solid.kinds.y == PICTURE_NONE {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        pbr_input.material.flags |= pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT;
        out.color = color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);

@if(MATERIAL_OIT_ENABLED) {
    if solid.kinds.w == ALPHA_BLEND {
        oit_draw(in.position, vec4(out.color.rgb * out.color.a, out.color.a));
        discard;
    }
}
    return out;
}
