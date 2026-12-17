//! Keep mutable LOD histories disjoint and concatenate in resident order.
use super::*;
use sashiko::jobs::SharedJobs;

struct Placements<'a> {
    props: &'a [Scenery],
    instances: &'a mut [lod::Instance],
    beds: &'a mut herbs::Beds,
}

impl<'a> From<&'a mut Patch> for Placements<'a> {
    fn from(patch: &'a mut Patch) -> Self {
        Self {
            props: &patch.surface.props,
            instances: &mut patch.instances,
            beds: &mut patch.beds,
        }
    }
}

impl Placements<'_> {
    fn draw(
        self,
        view: &LodView<'_>,
        palette: &landscape::Palette,
        flowers: Option<&herbs::Set>,
        visible: &mut Vec<RenderObject>,
        #[cfg(feature = "review")] mut review: Option<&mut Review>,
    ) {
        // The patch retains the same immutable surface used to build the instances.
        for (prop, item) in self
            .props
            .iter()
            .filter(|p| !matches!(p.kind, Prop::Tree | Prop::Fir))
            .zip(self.instances)
        {
            #[cfg(any(feature = "review", feature = "visual-qa"))]
            let start = visible.len();
            item.append(prop, palette, view, visible);
            #[cfg(feature = "visual-qa")]
            view.tag(
                visible,
                start,
                || {
                    (
                        format!("prop/{}", prop.id),
                        format!(
                            "generated {:?} id={} at {:?}",
                            prop.kind, prop.id, prop.position
                        ),
                    )
                },
                |o| {
                    Some(u8::from(
                        prop.kind == Prop::Boulder
                            && prop.size.x() < 5.
                            && o.mesh == palette.ridge.mesh,
                    ))
                },
                None,
            );
            #[cfg(feature = "review")]
            if let Some(s) = &mut review {
                s.picks.extend(
                    (start..visible.len())
                        .filter(|&i| visible[i].camera_visible)
                        .map(|i| ((false, prop.id), i)),
                );
            }
        }
        self.beds.draw(view, &palette.herbs, flowers, visible);
    }
}

struct DrawList {
    objects: Vec<RenderObject>,
    #[cfg(feature = "visual-qa")]
    parts: quality::Parts,
}

impl DrawList {
    fn new(capacity: usize) -> Self {
        Self {
            objects: Vec::with_capacity(capacity),
            #[cfg(feature = "visual-qa")]
            parts: Default::default(),
        }
    }

    fn collect<R>(
        &mut self,
        snapshot: &lod::LodSnapshot,
        #[cfg(feature = "visual-qa")] capture: bool,
        draw: impl FnOnce(&LodView<'_>, &mut Vec<RenderObject>) -> R,
    ) -> R {
        self.objects.clear();
        #[cfg(feature = "visual-qa")]
        self.parts.get_mut().clear();
        let view = LodView {
            snapshot,
            #[cfg(feature = "visual-qa")]
            parts: capture.then_some(&self.parts),
        };
        draw(&view, &mut self.objects)
    }

    fn append(&mut self, _view: &LodView<'_>, visible: &mut Vec<RenderObject>) {
        #[cfg(feature = "visual-qa")]
        if let Some(parts) = _view.parts {
            let offset = visible.len() as u32;
            parts
                .borrow_mut()
                .extend(self.parts.get_mut().drain(..).map(|mut p| {
                    p.token += offset;
                    p
                }));
        }
        visible.append(&mut self.objects);
    }
}

pub(in crate::desktop::scene) struct PlacementJobs {
    team: SharedJobs,
    regions: [DrawList; CELLS],
    forest: DrawList,
}

impl PlacementJobs {
    pub(in crate::desktop::scene) fn new(
        team: SharedJobs,
        peak: world::Population,
        trees: usize,
    ) -> Self {
        // At most three bush parts, or two LODs and one caster per plant.
        // Bound each list further by the prepared whole-neighbourhood budget.
        let per_patch = (3 * (peak.patch_props + peak.understory + peak.flowers))
            .min(peak.prop_draws)
            + landscape::LANDMARKS * 2;
        Self {
            team,
            regions: std::array::from_fn(|_| DrawList::new(per_patch)),
            forest: DrawList::new(trees),
        }
    }
}

impl Cover {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::desktop::scene) fn draw_placements(
        &mut self,
        game: &Game,
        view: &LodView<'_>,
        palette: &landscape::Palette,
        visible: &mut Vec<RenderObject>,
        jobs: Option<&mut PlacementJobs>,
        #[cfg(feature = "review")] mut review: Option<&mut Review>,
        forest: &mut forest::layer::Layer,
        camera: CameraView,
    ) -> Result<()> {
        let flowers = self.models.resident();
        #[cfg(feature = "review")]
        if let Some(s) = &mut review {
            s.picks.clear()
        }
        let Some(jobs) = jobs else {
            Self::patches(&mut self.cells, game, view, |_, patch| {
                Placements::from(patch).draw(
                    view,
                    palette,
                    flowers,
                    visible,
                    #[cfg(feature = "review")]
                    review.as_deref_mut(),
                );
            });
            return forest.draw(
                game.world.layout_owner(),
                view,
                camera,
                visible,
                #[cfg(feature = "review")]
                review,
            );
        };
        let snapshot = view.snapshot;
        #[cfg(feature = "visual-qa")]
        let capture = view.parts.is_some();
        let mut count = 0;
        let mut lists = jobs.regions.iter_mut();
        jobs.team.with(|team| {
            team.scope(|scope| {
                Self::patches(&mut self.cells, game, view, |_, patch| {
                    let list = lists.next().expect("one list per resident slot");
                    count += 1;
                    let placement = Placements::from(patch);
                    scope.spawn(move || {
                        #[cfg(feature = "tracy")]
                        let _span = sashiko::profiling::tracy::span!("valley.placements");
                        list.collect(
                            snapshot,
                            #[cfg(feature = "visual-qa")]
                            capture,
                            |view, visible| {
                                placement.draw(
                                    view,
                                    palette,
                                    flowers,
                                    visible,
                                    #[cfg(feature = "review")]
                                    None,
                                );
                            },
                        );
                    });
                });
                jobs.forest.collect(
                    snapshot,
                    #[cfg(feature = "visual-qa")]
                    capture,
                    |view, visible| {
                        forest.draw(
                            game.world.layout_owner(),
                            view,
                            camera,
                            visible,
                            #[cfg(feature = "review")]
                            None,
                        )
                    },
                )
            })
        })?;
        for list in &mut jobs.regions[..count] {
            list.append(view, visible);
        }
        jobs.forest.append(view, visible);
        Ok(())
    }
}
