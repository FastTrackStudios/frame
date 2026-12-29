//! Shader nodes' live inputs: each [`ShaderInput`] resolved against the
//! runtime's params, feeds and curve providers, for the effects stage
//! (`crate::render::fx::Frame::inputs`).

use std::collections::{BTreeMap, HashMap};

use crate::document::proto::{NodeId, ShaderInput, ShaderInputSource};
use crate::surface::proto::Axis;

use super::{Runtime, pick};

/// Per shader node, each input's values by name.
pub type ShaderData = HashMap<NodeId, BTreeMap<String, Vec<f32>>>;

impl Runtime {
    /// Set the host's clock (seconds): animated curve providers (a
    /// visualizer's playhead, an LFO drawn in vectors) read it as `time`.
    pub fn set_clock(&mut self, seconds: f64) {
        self.clock_s = seconds;
    }

    /// The clock [`Self::set_clock`] last set.
    #[must_use]
    pub fn clock(&self) -> f64 {
        self.clock_s
    }

    /// Whether any curve on the surface — a `Curve` control's or a shader
    /// input's — reads the clock.
    pub(super) fn reads_clock(&self) -> bool {
        self.clocked().any(|id| self.is_shown(id))
    }

    /// The nodes whose curve — a `Curve` control's or a shader input's —
    /// reads the clock.
    pub(crate) fn clocked(&self) -> impl Iterator<Item = NodeId> + '_ {
        use crate::surface::proto::ControlKind;
        let curves = self.index.curves.iter().copied().filter(|id| {
            matches!(
                self.surface.controls.get(id).map(|c| &c.kind),
                Some(ControlKind::Curve { provider, .. }) if self.curves.is_animated(provider)
            )
        });
        let shaders = self.index.shaders.iter().copied().filter(|id| {
            let fx = self.surface.scene.node(*id).and_then(|n| n.shader.as_ref());
            fx.is_some_and(|s| {
                s.inputs.iter().any(|i| match &i.source {
                    ShaderInputSource::Curve { provider, .. } => self.curves.is_animated(provider),
                    _ => false,
                })
            })
        });
        curves.chain(shaders)
    }

    /// Every shader node's inputs this frame: each input's values from its
    /// source, mapped and resampled as it asks. Inputs with no data yet (a
    /// feed that hasn't sent a frame, an unknown param) are left out — the
    /// shader reads them as empty.
    #[must_use]
    pub fn shader_inputs(&self) -> ShaderData {
        let mut out = ShaderData::new();
        let nodes = self.index.shaders.iter();
        for node in nodes.filter_map(|id| self.surface.scene.node(*id)) {
            let Some(fx) = node.shader.as_ref().filter(|s| !s.inputs.is_empty()) else {
                continue;
            };
            if !self.is_shown(node.id) {
                continue;
            }
            let values: BTreeMap<String, Vec<f32>> = fx
                .inputs
                .iter()
                .filter_map(|i| self.input_raw(i).map(|raw| (i.name.clone(), i.shape(&raw))))
                .collect();
            out.insert(node.id, values);
        }
        out
    }

    /// One input's values before shaping.
    fn input_raw(&self, input: &ShaderInput) -> Option<Vec<f64>> {
        match &input.source {
            ShaderInputSource::Param { addr } => self.real(addr).map(|v| vec![v]),
            ShaderInputSource::Stream {
                id,
                channel: Some(c),
            } => self.stream_value(id, Some(*c)).map(|v| vec![v]),
            ShaderInputSource::Stream { id, channel: None } => {
                self.streams.get(id).map(|f| f.to_vec())
            }
            ShaderInputSource::Const { values } => Some(values.clone()),
            ShaderInputSource::Curve {
                provider,
                inputs,
                series,
            } => {
                let all = self.curve_series(
                    provider,
                    inputs,
                    &Axis::Linear { min: 0.0, max: 1.0 },
                    None,
                )?;
                let s = pick(&all, series.as_deref())?;
                Some(s.points.iter().flat_map(|(x, y)| [*x, *y]).collect())
            }
        }
    }
}
