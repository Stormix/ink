//! Runs the model on the CPU with Tract.
//!
//! The file stores its weights as INT8 behind `DynamicQuantizeLinear`, which also quantizes each
//! activation by its largest value, so one outlier flattens the ordinary words of a line. Loading
//! folds those projections back into plain `f32` products, which leaves only the weights rounded.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tract_linalg::multithread::{Executor, multithread_tract_scope};
use tract_onnx::pb::tensor_proto::DataType;
use tract_onnx::pb::{GraphProto, ModelProto, NodeProto, TensorProto};
use tract_onnx::prelude::*;

use super::decode::{Logits, WIDTHS};

const OUTPUTS: [&str; 5] = [
    "action_logits",
    "left_punct_proj",
    "right_punct_proj",
    "case_logits",
    "span_logits",
];

pub struct Model {
    plan: Arc<TypedRunnableModel>,
    ids_first: bool,
    outputs: [usize; 5],
    /// Tract runs on one thread unless it is given others.
    threads: Executor,
}

impl Model {
    pub fn load(bytes: &[u8], projections: usize) -> Option<Self> {
        let onnx = tract_onnx::onnx()
            .with_ignore_value_info(true)
            .with_ignore_output_shapes(true);
        let mut proto = onnx.proto_model_for_read(&mut &*bytes).ok()?;
        let graph = proto.graph.as_ref()?;
        let ids_first = match inputs(graph)[..] {
            ["input_ids", "attention_mask"] => true,
            ["attention_mask", "input_ids"] => false,
            _ => return None,
        };
        let mut outputs = [0; 5];
        for (slot, name) in outputs.iter_mut().zip(OUTPUTS) {
            *slot = graph.output.iter().position(|output| output.name == name)?;
        }
        if fold_projections(&mut proto) != projections {
            return None;
        }
        let mut model = onnx.model_for_proto_model(&proto).ok()?;
        let length = model.symbols.sym("length");
        let fact = InferenceFact::dt_shape(i64::datum_type(), tvec!(1.to_dim(), length.to_dim()));
        for slot in 0..2 {
            model.set_input_fact(slot, fact.clone()).ok()?;
        }
        let plan = model.into_optimized().ok()?.into_runnable().ok()?;
        Some(Self {
            plan,
            ids_first,
            outputs,
            threads: Executor::multithread_with_name(4, "ink-cleanup"),
        })
    }

    /// Each token's scores.
    pub fn run(&self, input_ids: &[i32]) -> Option<Vec<Logits>> {
        let count = input_ids.len();
        let ids: Vec<i64> = input_ids.iter().map(|&id| i64::from(id)).collect();
        let ids = Tensor::from_shape(&[1, count], &ids).ok()?;
        let mask = Tensor::from_shape(&[1, count], &vec![1_i64; count]).ok()?;
        let inputs = if self.ids_first {
            tvec![ids.into(), mask.into()]
        } else {
            tvec![mask.into(), ids.into()]
        };
        let found = multithread_tract_scope(self.threads.clone(), || self.plan.run(inputs)).ok()?;
        let mut heads = Vec::with_capacity(WIDTHS.len());
        for (slot, width) in self.outputs.into_iter().zip(WIDTHS) {
            let tensor = found.get(slot)?;
            if tensor.shape() != [1, count, width] {
                return None;
            }
            let values = tensor.try_as_plain_ram().ok()?;
            heads.push(values.as_slice::<f32>().ok()?.to_vec());
        }
        Logits::from_heads(&heads, count)
    }
}

/// The graph's inputs, without the weights that older files also list there.
fn inputs(graph: &GraphProto) -> Vec<&str> {
    let weights: HashSet<&str> = graph.initializer.iter().map(|t| t.name.as_str()).collect();
    graph
        .input
        .iter()
        .map(|input| input.name.as_str())
        .filter(|name| !weights.contains(name))
        .collect()
}

/// A graph's nodes by what they produce, and its weights by name.
struct Names {
    producers: HashMap<String, usize>,
    weights: HashMap<String, usize>,
}

/// One `DynamicQuantizeLinear -> MatMulInteger -> Cast -> Mul` chain with constant weights.
struct Projection {
    input: String,
    weight: usize,
    zero_point: Option<usize>,
    scale: usize,
}

/// Replaces each quantized projection with a `MatMul`, and returns how many there were.
fn fold_projections(proto: &mut ModelProto) -> usize {
    let Some(graph) = proto.graph.as_mut() else {
        return 0;
    };
    let names = Names {
        producers: graph
            .node
            .iter()
            .enumerate()
            .flat_map(|(at, node)| node.output.iter().map(move |name| (name.clone(), at)))
            .collect(),
        weights: graph
            .initializer
            .iter()
            .enumerate()
            .map(|(at, tensor)| (tensor.name.clone(), at))
            .collect(),
    };
    let mut folded = Vec::new();
    let mut weights: HashMap<_, TensorProto> = HashMap::new();
    for (at, node) in graph.node.iter().enumerate() {
        let ("Mul", [a, b], [_]) = (
            node.op_type.as_str(),
            node.input.as_slice(),
            node.output.as_slice(),
        ) else {
            continue;
        };
        let Some(found) =
            projection(graph, &names, a, b).or_else(|| projection(graph, &names, b, a))
        else {
            continue;
        };
        let key = (found.weight, found.zero_point, found.scale);
        let weight = match weights.entry(key) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(slot) => {
                let zero_point = found.zero_point.map(|at| &graph.initializer[at]);
                let Some(weight) = dequantized(
                    &graph.initializer[found.weight],
                    zero_point,
                    &graph.initializer[found.scale],
                ) else {
                    continue;
                };
                slot.insert(weight)
            }
        };
        folded.push((
            at,
            NodeProto {
                input: vec![found.input, weight.name.clone()],
                output: node.output.clone(),
                name: format!("{}__f32", node.name),
                op_type: "MatMul".into(),
                ..Default::default()
            },
        ));
    }
    let count = folded.len();
    for (at, node) in folded {
        graph.node[at] = node;
    }
    graph.initializer.extend(weights.into_values());
    prune(graph);
    count
}

fn projection(graph: &GraphProto, names: &Names, cast: &str, scales: &str) -> Option<Projection> {
    let producer = |name: &str, kind: &str| {
        let node = &graph.node[*names.producers.get(name)?];
        (node.op_type == kind).then_some(node)
    };
    let weight = |name: &str| names.weights.get(name).copied();
    let [product] = producer(cast, "Cast")?.input.as_slice() else {
        return None;
    };
    let [quantized, w, zero_point, rest @ ..] =
        producer(product, "MatMulInteger")?.input.as_slice()
    else {
        return None;
    };
    let activation = producer(quantized, "DynamicQuantizeLinear")?;
    let ([input], [value, step, zero]) =
        (activation.input.as_slice(), activation.output.as_slice())
    else {
        return None;
    };
    let [a, b] = producer(scales, "Mul")?.input.as_slice() else {
        return None;
    };
    let scale = if a == step {
        b
    } else if b == step {
        a
    } else {
        return None;
    };
    if quantized != value || zero_point != zero {
        return None;
    }
    let zero_point = match rest.first().filter(|name| !name.is_empty()) {
        Some(name) => Some(weight(name)?),
        None => None,
    };
    Some(Projection {
        input: input.clone(),
        weight: weight(w)?,
        zero_point,
        scale: weight(scale)?,
    })
}

fn dequantized(
    weight: &TensorProto,
    zero_point: Option<&TensorProto>,
    scale: &TensorProto,
) -> Option<TensorProto> {
    let [rows, cols] = weight.dims[..] else {
        return None;
    };
    let (rows, cols) = (usize::try_from(rows).ok()?, usize::try_from(cols).ok()?);
    let values = floats(weight)?;
    let scales = floats(scale)?;
    let zeros = zero_point.map_or(Some(vec![0.0]), floats)?;
    let per_column = |values: &[f32]| values.len() == 1 || values.len() == cols;
    if values.len() != rows.checked_mul(cols)? || !per_column(&scales) || !per_column(&zeros) {
        return None;
    }
    let at = |values: &[f32], col: usize| values[if values.len() == 1 { 0 } else { col }];
    let raw_data: Vec<u8> = values
        .iter()
        .enumerate()
        .flat_map(|(index, value)| {
            let col = index % cols;
            ((value - at(&zeros, col)) * at(&scales, col)).to_le_bytes()
        })
        .collect();
    Some(TensorProto {
        dims: weight.dims.clone(),
        data_type: DataType::Float as i32,
        name: format!("{}__f32", weight.name),
        raw_data,
        ..Default::default()
    })
}

fn floats(tensor: &TensorProto) -> Option<Vec<f32>> {
    let raw = &tensor.raw_data;
    let ints = &tensor.int32_data;
    let values: Vec<f32> = match DataType::try_from(tensor.data_type).ok()? {
        DataType::Float if raw.is_empty() => tensor.float_data.clone(),
        DataType::Float => {
            let (chunks, rest) = raw.as_chunks();
            if !rest.is_empty() {
                return None;
            }
            chunks.iter().copied().map(f32::from_le_bytes).collect()
        }
        DataType::Int8 if raw.is_empty() => ints.iter().map(|&v| f32::from(v as i8)).collect(),
        DataType::Int8 => raw.iter().map(|&v| f32::from(v as i8)).collect(),
        DataType::Uint8 if raw.is_empty() => ints.iter().map(|&v| f32::from(v as u8)).collect(),
        DataType::Uint8 => raw.iter().map(|&v| f32::from(v)).collect(),
        _ => return None,
    };
    (!values.is_empty()).then_some(values)
}

/// Drops the nodes and weights that no output needs any more.
fn prune(graph: &mut GraphProto) {
    let mut live: HashSet<String> = graph.output.iter().map(|o| o.name.clone()).collect();
    let mut kept: Vec<NodeProto> = Vec::with_capacity(graph.node.len());
    while let Some(node) = graph.node.pop() {
        if node.output.iter().any(|name| live.contains(name)) {
            live.extend(node.input.iter().cloned());
            kept.push(node);
        }
    }
    kept.reverse();
    graph.node = kept;
    graph
        .initializer
        .retain(|tensor| live.contains(&tensor.name));
}
