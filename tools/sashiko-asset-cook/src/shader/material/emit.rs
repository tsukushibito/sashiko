//! Material graph to HLSL 2021. Only opcodes, integer slots and finite literals
//! reach the source, including in diagnostics-free builds.
use super::Diagnostic;
use sashiko_material::*;
use sashiko_renderer_pbr::material::{ArgumentLayout, MaterialProjection};
use std::fmt::Write;

fn literal(x: f32) -> String {
    // Preserve subnormals and the exact rounding of a Rust f32 constant.
    format!("asfloat(0x{:08x}u)", x.to_bits())
}
fn lane(i: usize) -> String {
    format!("arguments.data[{}].{}", i / 4, ["x", "y", "z", "w"][i % 4])
}
fn vector(i: usize) -> String {
    format!("float3({},{},{})", lane(i), lane(i + 1), lane(i + 2))
}
fn number(v: ValueRef) -> String {
    match v {
        ValueRef::Uniform(i) => lane(i),
        ValueRef::Literal(a) => literal(a[0]),
    }
}
fn scalar(v: Value) -> String {
    let mut expr = number(v.factor);
    if let Some((i, c)) = v.sample {
        write!(expr, "*texel{i}.{}", ["r", "g", "b", "a"][c as usize]).unwrap();
    }
    expr
}
fn rgb(v: Value) -> String {
    let mut expr = match v.factor {
        ValueRef::Uniform(i) => vector(i),
        ValueRef::Literal([r, g, b]) => {
            format!("float3({},{},{})", literal(r), literal(g), literal(b))
        }
    };
    if let Some((i, _)) = v.sample {
        write!(expr, "*texel{i}.rgb").unwrap();
    }
    expr
}
fn normal(t: &MaterialTemplate, v: Option<Normal>) -> String {
    let Some(n) = v else {
        return "float3(0.,0.,1.)".into();
    };
    let decoded = format!(
        "decode_material_normal(texel{}.rgb,{},{}u)",
        n.map,
        number(n.scale),
        n.encoding as u32
    );
    let Some(i) = t.maps()[n.map].normal_frame() else {
        return decoded;
    };
    format!(
        "orient_normal({decoded},float4({}, {}, {}, {}))",
        lane(i),
        lane(i + 1),
        lane(i + 2),
        lane(i + 3)
    )
}

fn sample(out: &mut String, i: usize, m: &MapBinding) {
    let set = m.texture.uv.set;
    writeln!(out, "    UvGradient g{i} = uv{set};").unwrap();
    if let Some(offset) = m.transform {
        writeln!(
            out,
            "    g{i} = transform_uv(g{i},{},{});",
            vector(offset),
            vector(offset + 3)
        )
        .unwrap();
    }
    writeln!(
        out,
        "    float4 texel{i} = material_texel(map{i}, state{i}, arguments.tags[{}] >> {}u, g{i});",
        i / 6,
        i % 6 * 5
    )
    .unwrap();
}

fn surface(t: &MaterialTemplate, m: &Substrate, i: usize, linear: bool) -> String {
    let roughness = scalar(m.roughness);
    let diff = m
        .diffuse_roughness
        .map(scalar)
        .unwrap_or_else(|| roughness.clone());
    let detail = scalar(m.detail_weight);
    let mut color = rgb(m.base_color);
    if let Some(other) = m.detail_color {
        write!(color, " * lerp(1.,{}, {detail})", rgb(other)).unwrap();
    }
    let mut n = normal(t, m.normal);
    if m.detail_normal.is_some() {
        n = format!(
            "detail_normal({n}, {}, {detail})",
            normal(t, m.detail_normal)
        );
    }
    let mut expr = format!(
        "material_base(frame, {n}, {color}, {}, {roughness}, {}, {}, {}, lerp(1., {}, {}), {}, {}u, {diff})",
        scalar(m.metallic),
        scalar(m.ior),
        scalar(m.specular),
        rgb(m.specular_color),
        scalar(m.ao),
        scalar(m.ao_strength),
        rgb(m.emission_nits),
        m.diffuse_model as u32
    );
    if linear {
        // Keep the decoded tangent normal. DXC discards the unused world transform.
        write!(expr, "; c{i}.n={n}").unwrap();
    }
    expr
}

fn operations(
    t: &MaterialTemplate,
    declarations: &mut String,
    body: &mut String,
    direct: &mut String,
    rect: &mut String,
) {
    // Graph validation guarantees that only surfaces and blends feed this output.
    let substrate = match t.operations().last() {
        Some(Operation::Decals { base, .. }) => t.operations().get(*base),
        other => other,
    };
    let linear = matches!(
        substrate,
        Some(Operation::GroundPages {
            linear_bed_normals: true,
            ..
        })
    );
    // Unpack before any substrate blend can consume the bank factor.
    if let Some(Operation::GroundPages {
        compact_site: true,
        weights,
        extra,
        ..
    }) = substrate
    {
        writeln!(
            body,
            "    GroundSite packed_site=ground_compact_site(texel{weights},texel{extra}.a);"
        )
        .unwrap();
    }
    for (i, op) in t.operations().iter().enumerate() {
        writeln!(declarations, "static MaterialClosure c{i};").unwrap();
        let mut response = format!("material_response(c{i},v,l,h,vh)");
        let mut area = format!("rect_response(rect,v,c{i})");
        let expr = match op {
            Operation::MicroVisibility { base, map } => {
                // Store the cone in world space, so a transformed instance
                // follows the sun without a new bake. Keep VSM independent.
                writeln!(declarations, "static float4 cone{i};").unwrap();
                writeln!(body, "    float2 tilt{i}=texel{map}.rg*2.-1.;
    cone{i}=float4(material_world(frame,float3(tilt{i},sqrt(saturate(1.-dot(tilt{i},tilt{i}))))),saturate(texel{map}.a));").unwrap();
                writeln!(direct, "    float horizon{i}=sqrt(1.-cone{i}.w);
    float lit{i}=smoothstep(horizon{i}-.16,horizon{i}+.16,dot(cone{i}.xyz,l))*saturate(4.*cone{i}.w);").unwrap();
                response = format!("r{base}*lerp(1.,lit{i},saturate(2.*(1.-cone{i}.w)))");
                area = format!("r{base}");
                format!("c{base}; c{i}.ao*=.25+.75*cone{i}.w")
            }
            Operation::Decals {
                base,
                atlas,
                receiver,
                sequence,
            } => {
                declarations.push_str(include_str!("decals.hlsli"));
                let range = rgb(Value {
                    factor: *sequence,
                    sample: None,
                });
                format!(
                    "project_decals(c{base},frame.n,world,world_dx,world_dy,map{atlas},state{atlas},{},{range})",
                    number(*receiver)
                )
            }
            Operation::Mineral {
                base,
                color,
                relief,
                weather,
                inverse_period,
                film,
            } => {
                declarations.push_str(include_str!("mineral.hlsli"));
                let tag = |i: usize| format!("(arguments.tags[{}] >> {}u)", i / 6, i % 6 * 5);
                format!(
                    "mineral_surface(c{base},frame,world,world_dx,world_dy,uv0.uv,{},{},map{color},state{color},{},map{relief},state{relief},{},map{weather},state{weather},{})",
                    literal(*inverse_period),
                    scalar(*film),
                    tag(*color),
                    tag(*relief),
                    tag(*weather)
                )
            }
            Operation::Surface(m) => surface(t, m, i, linear),
            Operation::GroundPages {
                base,
                compact_site,
                pages,
                near,
                linear_bed_normals: _,
                weights,
                extra,
                water,
            } => {
                declarations.push_str(include_str!("ground_site.hlsli"));
                declarations.push_str(include_str!("ground_pages.hlsli"));
                if linear {
                    writeln!(body, "    c{base}.n=material_world(frame,c{base}.n);").unwrap();
                }
                let site = if *compact_site {
                    "packed_site".to_owned()
                } else {
                    let hybrid = near.is_some();
                    format!(
                        "ground_site(uv0.uv,map{weights},map{extra},state{extra},texel{weights},{hybrid})"
                    )
                };
                let args = format!(
                    "c{base},frame,view,uv1,uv0,{site},texel{water},map{pages},state{pages}"
                );
                if let Some([color, relief]) = near {
                    declarations.push_str(include_str!("ground.hlsli"));
                    declarations.push_str(include_str!("ground_hybrid.hlsli"));
                    format!(
                        "ground_hybrid({args},map{color},state{color},map{relief},state{relief})"
                    )
                } else {
                    format!("ground_pages({args})")
                }
            }
            Operation::GroundCover {
                base,
                color,
                relief,
                weights,
                extra,
                water,
            } => {
                declarations.push_str(include_str!("ground_site.hlsli"));
                declarations.push_str(include_str!("ground.hlsli"));
                format!(
                    "ground_cover(c{base},frame,view,uv1,ground_site(uv0.uv,map{weights},map{extra},state{extra},texel{weights},false),texel{water},map{color},state{color},map{relief},state{relief})"
                )
            }
            Operation::Mix { a, b, weight } | Operation::Blend { a, b, weight } => {
                writeln!(declarations, "static float w{i};").unwrap();
                writeln!(body, "    w{i}=saturate({});", scalar(*weight)).unwrap();
                if matches!(op, Operation::Mix { .. }) {
                    response = format!("lerp(r{a},r{b},w{i})");
                    area.clone_from(&response);
                }
                let mut expr = format!("interpolate_closure(c{a},c{b},w{i})");
                if linear {
                    write!(expr, "; c{i}.n=lerp(c{a}.n,c{b}.n,w{i})").unwrap();
                }
                expr
            }
            Operation::Coat {
                base,
                weight,
                roughness,
                normal: n,
            } => {
                writeln!(
                    declarations,
                    "static float w{i}, rough{i};\nstatic float3 n{i};"
                )
                .unwrap();
                writeln!(
                    body,
                    "    w{i}=saturate({}); rough{i}=saturate({}); n{i}=material_world(frame,{});",
                    scalar(*weight),
                    scalar(*roughness),
                    normal(t, *n)
                )
                .unwrap();
                area = format!("rect_coat(rect,v,r{base},n{i},w{i},rough{i})");
                response = format!("coat_response(r{base},n{i},w{i},rough{i},v,l,h,vh)");
                format!("coat_projection(c{base},n{i},w{i},rough{i},view)")
            }
            Operation::Sheen {
                base,
                color,
                roughness,
            } => {
                writeln!(
                    declarations,
                    "static float3 tint{i};\nstatic float rough{i};"
                )
                .unwrap();
                writeln!(
                    body,
                    "    tint{i}=saturate({}); rough{i}=saturate({});",
                    rgb(*color),
                    scalar(*roughness)
                )
                .unwrap();
                area = format!("rect_sheen(rect,v,r{base},c{base}.n,tint{i},rough{i})");
                response = format!("sheen_response(r{base},c{base}.n,tint{i},rough{i},v,l,h)");
                format!("sheen_projection(c{base},tint{i},rough{i})")
            }
        };
        writeln!(body, "    c{i}={expr};").unwrap();
        writeln!(direct, "    float3 r{i}={response};").unwrap();
        writeln!(rect, "    float3 r{i}={area};").unwrap();
    }
}

/// A compute caller reconstructs the gradients and has already tested coverage.
/// Both entry points share exactly the same sample code.
pub(super) fn include(
    t: &MaterialTemplate,
    coverage_only: bool,
    diagnostic: Option<Diagnostic>,
) -> std::result::Result<String, crate::Error> {
    let layout = ArgumentLayout::for_template(
        t,
        if coverage_only {
            MaterialProjection::Coverage
        } else {
            MaterialProjection::Surface
        },
    )?;
    let coverage = t.coverage();
    let mut output = String::from(
        "#define SASHIKO_GRAPH 1\n#include \"closure.hlsli\"\nstruct Arguments { uint4 tags;",
    );
    if layout.bytes > 16 {
        write!(output, " float4 data[{}];", layout.bytes / 16 - 1)?;
    }
    output.push_str(" };\nConstantBuffer<Arguments> arguments : register(b1,space0);\n");
    for i in 0..layout.maps {
        writeln!(
            output,
            "Texture2D<float4> map{i} : register(t{i},space1);\nSamplerState state{i} : register(s{},space1);",
            ArgumentLayout::sampler_slot(i)
        )?;
    }
    let mut body = String::new();
    for (i, m) in t.maps().iter().take(coverage.maps).enumerate() {
        sample(&mut body, i, m);
    }
    writeln!(
        body,
        "    float alpha = saturate({});",
        scalar(coverage.opacity)
    )?;
    body.push_str("#ifndef SASHIKO_COMPUTE_MATERIAL\n");
    if !coverage.double_sided {
        body.push_str("    if (!front) discard;\n");
    }
    match coverage.mode {
        AlphaMode::Mask => writeln!(
            body,
            "    if (alpha < {}) discard;",
            scalar(coverage.cutoff)
        )?,
        AlphaMode::Blend if coverage_only => body.push_str("    discard;\n"),
        AlphaMode::Blend => body.push_str("    if (!(alpha > 0.)) discard;\n"),
        AlphaMode::Opaque => {}
    }
    body.push_str("#endif\n");
    if coverage_only {
        writeln!(
            output,
            "void graph_coverage(UvGradient uv0, UvGradient uv1, bool front) {{\n{body}}}
void graph_mask(float2 a, float2 b, bool front) {{
    graph_coverage(material_uv_gradient(a), material_uv_gradient(b), front);
}}"
        )?;
    } else {
        for (i, m) in t.maps().iter().enumerate().skip(coverage.maps) {
            sample(&mut body, i, m);
        }
        body.push_str(
            "    MaterialFrame frame = material_frame(world_normal,world_tangent,front);\n",
        );
        let mut direct = String::new();
        let mut rect = String::new();
        operations(t, &mut output, &mut body, &mut direct, &mut rect);
        let root = t.operations().len() - 1;
        if let Some(mode) = diagnostic {
            match mode {
                Diagnostic::Flat | Diagnostic::Minimal => {
                    // Keep graph coverage and the ABI. DXC removes unreachable texels.
                    writeln!(
                        body,
                        "    c{root}=material_base(frame,float3(0,0,1),0.32,0.,0.65,1.5,1.,1.,1.,0.,0u,0.65);"
                    )?;
                    direct = format!("    float3 r{root}=material_response(c{root},v,l,h,vh);");
                    rect = format!("    float3 r{root}=rect_response(rect,v,c{root});");
                    if mode == Diagnostic::Minimal {
                        output.push_str("\n#define SASHIKO_DIAG_MINIMAL\n");
                    }
                }
                Diagnostic::NoCover => output.insert_str(0, "#define SASHIKO_DIAG_NO_COVER\n"),
                Diagnostic::NoNormal => output.insert_str(0, "#define SASHIKO_DIAG_NO_NORMAL\n"),
                Diagnostic::Unlit => output.push_str("\n#define SASHIKO_DIAG_UNLIT\n"),
                Diagnostic::NoDdgi => output.push_str("\n#define SASHIKO_DIAG_NO_DDGI\n"),
                Diagnostic::NoDirectional => {
                    output.push_str("\n#define SASHIKO_DIAG_NO_DIRECTIONAL\n")
                }
                Diagnostic::NoShadow => output.push_str("\n#define SASHIKO_DIAG_NO_SHADOW\n"),
            }
        }
        let opacity = if coverage.mode == AlphaMode::Blend {
            "alpha"
        } else {
            "1."
        };
        let position = if t
            .operations()
            .iter()
            .any(|op| matches!(op, Operation::Mineral { .. } | Operation::Decals { .. }))
        {
            // The triplanar ABI supplies world gradients in both the raster
            // and compute callers. Mineral already requests this signature.
            if t.operations()
                .iter()
                .any(|op| matches!(op, Operation::Decals { .. }))
            {
                output
                    .push_str("\n#ifndef SASHIKO_TRIPLANAR\n#define SASHIKO_TRIPLANAR 1\n#endif\n");
            }
            ", float3 world, float3 world_dx, float3 world_dy"
        } else {
            ""
        };
        writeln!(
            output,
            r#"
#define SASHIKO_GRAPH_LIGHTING
MaterialClosure material_projection() {{ return c{root}; }}
MaterialSample graph_sample(float3 world_normal, float4 world_tangent, UvGradient uv0,
    UvGradient uv1, bool front, float3 view{position}) {{
{body}
    MaterialSample result;
    result.output_alpha = {opacity};
    result.surface = project_material(c{root},frame.n);
    return result;
}}
float3 graph_direct(float3 v, float3 l) {{
    float3 h=unit_or(v+l,c{root}.n);
    float vh=saturate(dot(v,h));
{direct}
    return r{root};
}}
#ifdef BISTRO_LOCAL_LIGHTS
#include "rect_light.hlsli"
float3 graph_rect(RectGeometry rect, float3 v) {{
{rect}
    return r{root};
}}
#endif"#
        )?;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn world_coordinates_are_requested_for_projected_shading_only() {
        let g = MaterialGraph::from(Material::dielectric());
        let old = include(&g.compile().unwrap(), false, None).unwrap();
        let projected = g.clone().layer(Layer::decals()).compile().unwrap();
        let decal = include(&projected, false, None).unwrap();
        assert!(decal.contains("#define SASHIKO_TRIPLANAR"));
        assert!(decal.contains("project_decals(c0,frame.n,world,world_dx,world_dy,"));
        assert!(decal.contains("float3 r1=material_response(c1,"));
        assert!(decal.contains("float3 r1=rect_response(rect,v,c1)"));
        assert_eq!(
            include(&projected, true, None).unwrap(),
            include(&g.compile().unwrap(), true, None).unwrap()
        );
        let mineral = g
            .layer(Layer::Mineral {
                color: "stone".into(),
                relief: "relief".into(),
                weather: "dust".into(),
                period_m: 2.56,
                film: Scalar::parameter("film", Scope::Instance, 0.),
            })
            .compile()
            .unwrap();
        let text = include(&mineral, false, None).unwrap();
        let depth = include(&mineral, true, None).unwrap();
        assert!(text.contains("#define SASHIKO_TRIPLANAR"));
        assert!(text.contains("mineral_surface(c0,frame,world,world_dx,world_dy,uv0.uv,"));
        assert!(text.contains("float3 view, float3 world, float3 world_dx, float3 world_dy"));
        for other in [old, depth] {
            assert!(!other.contains("SASHIKO_TRIPLANAR"));
            assert!(!other.contains("world_dx"));
        }
    }
    #[test]
    fn linear_bed_projects_only_the_final_blend() {
        let grain = |name: &str| {
            let mut map = texture(name);
            map.uv.set = 1;
            Material::dielectric().normal(map)
        };
        let mut g = MaterialGraph::from(grain("soil"));
        let b = g.push(grain("gravel"));
        g.output = g.push(Node::Blend {
            a: g.output,
            b,
            weight: 0.6.into(),
        });
        let pages = |linear_bed_normals| Layer::GroundPages {
            compact_site: false,
            pages: "pages".into(),
            weights: "weights".into(),
            extra: "extra".into(),
            water: "water".into(),
            near: None,
            linear_bed_normals,
        };
        let old = g.clone().layer(pages(false)).compile().unwrap();
        let mut packed = pages(true);
        let Layer::GroundPages { compact_site, .. } = &mut packed else {
            unreachable!()
        };
        *compact_site = true;
        let text = include(&g.clone().layer(packed).compile().unwrap(), false, None).unwrap();
        assert!(text.contains("ground_compact_site(texel"));
        assert!(!text.contains("ground_site(uv0"));
        let bed = g.layer(pages(true));
        let new = bed.compile().unwrap();
        let projected = bed.layer(Layer::decals()).compile().unwrap();
        let stamped = include(&projected, false, None).unwrap();
        assert!(stamped.contains("c2.n=lerp(c0.n,c1.n,w2);"));
        assert_eq!(
            stamped.matches("c2.n=material_world(frame,c2.n);").count(),
            1
        );
        assert!(stamped.contains("c4=project_decals(c3,"));
        assert_eq!(new.coverage_key(), projected.coverage_key());
        assert_eq!(
            include(&old, true, None).unwrap(),
            include(&new, true, None).unwrap()
        );
        let regular = include(&old, false, None).unwrap();
        let linear = include(&new, false, None).unwrap();
        assert!(!regular.contains("c2.n=lerp("));
        assert!(linear.contains("c0.n=decode_material_normal("));
        assert!(linear.contains("c1.n=decode_material_normal("));
        assert!(linear.contains("c2.n=lerp(c0.n,c1.n,w2);"));
        assert_eq!(
            linear.matches("c2.n=material_world(frame,c2.n);").count(),
            1
        );
        assert!(linear.contains("c3=ground_pages(c2,frame,"));
    }

    #[test]
    fn material_source_is_data_only_and_coverage_is_independent() {
        let bad = "a\"; #include <fake>";
        let mut normal = texture("norm");
        normal.uv.rotation = 0.6;
        let mut g = Material::dielectric()
            .base_color(texture(bad))
            .normal(normal)
            .coat(Coat::new().weight(Scalar::parameter(bad, Scope::Instance, 0.)));
        g.coverage = Coverage {
            mode: AlphaMode::Mask,
            opacity: texture(bad).channel(Channel::A),
            ..Coverage::default()
        };
        let t = g.compile().unwrap();
        let color = include(&t, false, None).unwrap();
        assert!(!color.contains("fake"));
        assert_eq!(color.matches("material_texel(").count(), 2);
        assert!(color.contains("coat_response"));
        assert!(color.contains("orient_normal(decode_material_normal("));
        assert!(color.contains("rect_coat("));
        let depth = include(&t, true, None).unwrap();
        assert!(!depth.contains("coat_response"));
        assert!(!depth.contains("graph_rect"));
        assert!(!depth.contains("orient_normal"));
        assert_eq!(depth.matches("material_texel(").count(), 1);
        assert!(
            depth.contains(
                "graph_coverage(material_uv_gradient(a), material_uv_gradient(b), front)"
            )
        );
        assert!(depth.contains("discard"));
        for mode in [
            "flat",
            "no-cover",
            "no-normal",
            "unlit",
            "no-ddgi",
            "no-directional",
            "no-shadow",
            "minimal",
        ] {
            let diagnostic = Some(Diagnostic::parse(mode).unwrap());
            assert_eq!(include(&t, true, diagnostic).unwrap(), depth);
            let variant = include(&t, false, diagnostic).unwrap();
            assert!(variant.contains("discard"));
            assert!(!variant.contains("fake"));
            assert_ne!(variant, color);
        }
    }
}
