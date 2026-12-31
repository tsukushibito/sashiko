use super::*;
const UNIT: [f32; 2] = [0., 1.];
const SIGNED: [f32; 2] = [f32::MIN, f32::MAX];
const POSITIVE: [f32; 2] = [0., f32::MAX];

trait Lanes: Copy + PartialEq + Default {
    fn lanes(&self) -> &[f32];
    fn rgb(self) -> Rgb;
}
impl Lanes for f32 {
    fn lanes(&self) -> &[f32] {
        std::slice::from_ref(self)
    }
    fn rgb(self) -> Rgb {
        [self; 3]
    }
}
impl Lanes for Rgb {
    fn lanes(&self) -> &[f32] {
        self
    }
    fn rgb(self) -> Rgb {
        self
    }
}

#[derive(Default)]
pub(super) struct Builder {
    pub parameters: Vec<Parameter>,
    pub maps: Vec<MapBinding>,
    pub values: Vec<f32>,
    pub normal_uv: Option<u8>,
    /// Source validation also checks nodes which will later be eliminated.
    checking: bool,
}
pub(crate) fn validate_inputs(graph: &MaterialGraph) -> Result<()> {
    let mut b = Builder {
        checking: true,
        ..Default::default()
    };
    b.coverage(&graph.coverage)?;
    for (i, node) in graph.nodes.iter().enumerate() {
        b.op(node, |id| id.0)
            .map_err(|e| MaterialError(format!("node {i}: {e}")))?;
    }
    Ok(())
}

impl Builder {
    fn store(&mut self, lanes: &[f32]) -> usize {
        let offset = self.values.len();
        self.values.extend_from_slice(lanes);
        offset
    }
    fn factor<T: Lanes>(&mut self, f: &Factor<T>, bounds: [f32; 2]) -> Result<ValueRef> {
        let value = f.value();
        let lanes = value.lanes();
        if !lanes
            .iter()
            .all(|v| v.is_finite() && (bounds[0]..=bounds[1]).contains(v))
        {
            return reject(format!("factor {lanes:?} outside {bounds:?}"));
        }
        match f {
            Factor::Fixed { .. } => Ok(ValueRef::Literal(value.rgb())),
            Factor::Value(_) => Ok(ValueRef::Uniform(self.store(lanes))),
            Factor::Parameter {
                parameter, scope, ..
            } => {
                if parameter.trim().is_empty() {
                    return reject("empty parameter name");
                }
                if let Some(p) = self
                    .parameters
                    .iter_mut()
                    .find(|p| p.name == *parameter && p.scope == *scope)
                {
                    if p.width != lanes.len() || self.values[p.offset..p.offset + p.width] != *lanes
                    {
                        return reject(format!("conflicting parameter {parameter}"));
                    }
                    p.bounds[0] = p.bounds[0].max(bounds[0]);
                    p.bounds[1] = p.bounds[1].min(bounds[1]);
                    return Ok(ValueRef::Uniform(p.offset));
                }
                let offset = self.store(lanes);
                self.parameters.push(Parameter {
                    name: parameter.clone(),
                    scope: *scope,
                    offset,
                    width: lanes.len(),
                    bounds,
                });
                Ok(ValueRef::Uniform(offset))
            }
        }
    }

    fn map(&mut self, texture: &Texture, kind: SampleKind) -> Result<usize> {
        texture.validate()?;
        if self.checking {
            return Ok(0);
        }
        if let Some(index) = self
            .maps
            .iter()
            .position(|m| m.kind == kind && m.texture == *texture)
        {
            return Ok(index);
        }
        let uv = texture.uv;
        let rows = uv.rows();
        let transform = (rows != Uv::default().rows()).then(|| {
            let offset = self.store(rows.as_flattened());
            if kind == SampleKind::Normal {
                // UV = R * S. Undo rotation and reflection for the tangent
                // components, without applying tiling frequency to the slope.
                let (s, c) = uv.rotation.sin_cos();
                let [x, y] = uv.scale.map(|v| if v < 0. { -1. } else { 1. });
                self.store(&[x * c, x * s, -y * s, y * c]);
            }
            offset
        });
        let index = self.maps.len();
        self.maps.push(MapBinding {
            texture: texture.clone(),
            kind,
            needs_normal_z: false,
            transform,
        });
        Ok(index)
    }

    fn value<T: Lanes>(
        &mut self,
        input: &Input<T>,
        kind: SampleKind,
        bounds: [f32; 2],
    ) -> Result<Value> {
        let factor = self.factor(input.factor(), bounds)?;
        let sample = if let Input::Map {
            texture, channel, ..
        } = input
        {
            if input.factor().value().lanes().len() == 3 && *channel != Channel::R {
                return reject("an RGB port takes all color channels");
            }
            if input.is_fixed_zero() && !self.checking {
                None
            } else {
                Some((self.map(texture, kind)?, *channel))
            }
        } else {
            None
        };
        Ok(Value { factor, sample })
    }

    fn unit(&mut self, x: &Scalar) -> Result<Value> {
        self.value(x, SampleKind::Linear, UNIT)
    }
    fn normal(&mut self, n: &Option<NormalMap>) -> Result<Option<Normal>> {
        let Some(n) = n else { return Ok(None) };
        if !self.checking && n.scale == (Factor::Fixed { fixed: 0. }) {
            return Ok(None);
        }
        if !self.checking {
            let set = n.texture.uv.set;
            if *self.normal_uv.get_or_insert(set) != set {
                return reject("normal maps sharing a mesh tangent must use the same UV set");
            }
        }
        let map = self.map(&n.texture, SampleKind::Normal)?;
        if !self.checking && n.encoding == NormalEncoding::Xyz {
            self.maps[map].needs_normal_z = true;
        }
        Ok(Some(Normal {
            map,
            scale: self.factor(&n.scale, SIGNED)?,
            encoding: n.encoding,
        }))
    }
    pub fn coverage(&mut self, c: &Coverage) -> Result<CoverageProgram> {
        // Alpha is linear even in a sampled sRGB view.
        let opacity = if self.checking || c.mode != AlphaMode::Opaque {
            self.value(
                &c.opacity,
                if matches!(
                    c.opacity,
                    Input::Map {
                        channel: Channel::A,
                        ..
                    }
                ) {
                    SampleKind::Srgb
                } else {
                    SampleKind::Linear
                },
                UNIT,
            )?
        } else {
            Value::ONE
        };
        let cutoff = if c.mode == AlphaMode::Mask {
            Value {
                factor: self.factor(&Factor::Value(c.cutoff), POSITIVE)?,
                sample: None,
            }
        } else {
            Value::ZERO
        };
        Ok(CoverageProgram {
            mode: c.mode,
            double_sided: c.double_sided,
            opacity,
            cutoff,
            maps: self.maps.len(),
            floats: self.values.len(),
        })
    }

    fn ground_map(&mut self, image: &str) -> Result<usize> {
        self.site_map(image, SampleKind::Linear)
    }

    fn site_map(&mut self, image: &str, kind: SampleKind) -> Result<usize> {
        if self.normal_uv.is_some_and(|set| set != 1) {
            return reject("ground cover needs UV1 tangents");
        }
        self.normal_uv = Some(1);
        let mut map = texture(image);
        map.sampler = Sampler {
            u: Address::Clamp,
            v: Address::Clamp,
            mip: None,
            ..Default::default()
        };
        self.map(&map, kind)
    }

    fn ground_sources(&mut self, color: &str, relief: &str) -> Result<[usize; 2]> {
        let atlas = |image: &str| {
            let mut map = texture(image);
            map.uv.set = 1;
            map
        };
        Ok([
            self.map(&atlas(color), SampleKind::Srgb)?,
            self.map(&atlas(relief), SampleKind::Linear)?,
        ])
    }

    pub fn op(&mut self, node: &Node, index: impl Fn(SurfaceId) -> usize) -> Result<Operation> {
        Ok(match node {
            Node::Mix { a, b, weight } => Operation::Mix {
                a: index(*a),
                b: index(*b),
                weight: self.unit(weight)?,
            },
            Node::Blend { a, b, weight } => Operation::Blend {
                a: index(*a),
                b: index(*b),
                weight: self.unit(weight)?,
            },
            Node::Layer { base, layer } => match layer {
                Layer::Decals {
                    atlas,
                    receiver,
                    sequence,
                } => {
                    let mut map = texture(atlas);
                    map.sampler.u = Address::Clamp;
                    map.sampler.v = Address::Clamp;
                    Operation::Decals {
                        base: index(*base),
                        atlas: self.map(&map, SampleKind::Linear)?,
                        receiver: self.factor(receiver, [1., 255.])?,
                        sequence: self.factor(sequence, [0., u16::MAX as f32])?,
                    }
                }
                Layer::MicroVisibility { texture } => Operation::MicroVisibility {
                    base: index(*base),
                    map: self.map(texture, SampleKind::Linear)?,
                },
                Layer::GroundPages {
                    pages,
                    compact_site,
                    near,
                    linear_bed_normals,
                    weights,
                    extra,
                    water,
                } => Operation::GroundPages {
                    compact_site: *compact_site,
                    base: index(*base),
                    pages: self.ground_map(pages)?,
                    linear_bed_normals: *linear_bed_normals,
                    near: near
                        .as_ref()
                        .map(|[c, r]| self.ground_sources(c, r))
                        .transpose()?,
                    weights: self.ground_map(weights)?,
                    extra: self.site_map(
                        extra,
                        if *compact_site {
                            SampleKind::Srgb
                        } else {
                            SampleKind::Linear
                        },
                    )?,
                    water: self.ground_map(water)?,
                },
                Layer::Mineral {
                    color,
                    relief,
                    weather,
                    period_m,
                    film,
                } => {
                    if !(0.05..=128.).contains(period_m) {
                        return reject("invalid mineral texture period");
                    }
                    Operation::Mineral {
                        base: index(*base),
                        color: self.map(&texture(color), SampleKind::Srgb)?,
                        relief: self.map(&texture(relief), SampleKind::Linear)?,
                        weather: self.map(&texture(weather), SampleKind::Linear)?,
                        inverse_period: period_m.recip(),
                        film: self.unit(film)?,
                    }
                }
                Layer::GroundCover {
                    color,
                    relief,
                    weights,
                    extra,
                    water,
                    ..
                } => {
                    let weights = self.ground_map(weights)?;
                    let extra = self.ground_map(extra)?;
                    let water = self.ground_map(water)?;
                    let [color, relief] = self.ground_sources(color, relief)?;
                    Operation::GroundCover {
                        base: index(*base),
                        weights,
                        extra,
                        water,
                        color,
                        relief,
                    }
                }
                Layer::Coat(c) => Operation::Coat {
                    base: index(*base),
                    weight: self.unit(&c.weight)?,
                    roughness: self.unit(&c.roughness)?,
                    normal: self.normal(&c.normal)?,
                },
                Layer::Sheen(s) => Operation::Sheen {
                    base: index(*base),
                    color: self.value(&s.color, SampleKind::Srgb, UNIT)?,
                    roughness: self.unit(&s.roughness)?,
                },
            },
            Node::Surface { material: m } => {
                if m.ior.map().is_some() {
                    return reject("IOR requires a scalar value or parameter");
                }
                let detail = self.checking
                    || ((m.detail_color.is_some() || m.detail_normal.is_some())
                        && !m.detail_weight.is_fixed_zero());
                let ao =
                    self.checking || (m.ao != Scalar::fixed(1.) && !m.ao_strength.is_fixed_zero());
                let spec = self.checking || m.metallic != Scalar::fixed(1.);
                Operation::Surface(Box::new(Substrate {
                    base_color: self.value(&m.base_color, SampleKind::Srgb, UNIT)?,
                    metallic: self.unit(&m.metallic)?,
                    roughness: self.unit(&m.roughness)?,
                    normal: self.normal(&m.normal)?,
                    detail_color: if detail {
                        m.detail_color
                            .as_ref()
                            .map(|v| self.value(v, SampleKind::Srgb, UNIT))
                            .transpose()?
                    } else {
                        None
                    },
                    detail_normal: if detail {
                        self.normal(&m.detail_normal)?
                    } else {
                        None
                    },
                    detail_weight: if detail {
                        self.unit(&m.detail_weight)?
                    } else {
                        Value::ONE
                    },
                    ior: if spec {
                        self.value(&m.ior, SampleKind::Linear, [1., f32::MAX])?
                    } else {
                        Value::ONE
                    },
                    specular: if spec {
                        self.unit(&m.specular)?
                    } else {
                        Value::ZERO
                    },
                    specular_color: if spec && (self.checking || !m.specular.is_fixed_zero()) {
                        self.value(&m.specular_color, SampleKind::Srgb, UNIT)?
                    } else {
                        Value::ONE
                    },
                    ao: if ao { self.unit(&m.ao)? } else { Value::ONE },
                    ao_strength: if ao {
                        self.unit(&m.ao_strength)?
                    } else {
                        Value::ONE
                    },
                    emission_nits: self.value(&m.emission_nits, SampleKind::Srgb, POSITIVE)?,
                    diffuse_model: m.diffuse_model,
                    diffuse_roughness: if self.checking || m.diffuse_model != DiffuseModel::Lambert
                    {
                        m.diffuse_roughness
                            .as_ref()
                            .map(|x| self.unit(x))
                            .transpose()?
                    } else {
                        None
                    },
                }))
            }
        })
    }
}
