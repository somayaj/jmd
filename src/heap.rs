use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use anyhow::{anyhow, Context, Result};
use jvm_hprof::heap_dump::{ObjectArray, PrimitiveArray, PrimitiveArrayType, SubRecord};
use jvm_hprof::{Id, IdSize, LoadClass, RecordTag, parse_hprof};
use memmap2::Mmap;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct HeapClassRow {
    pub class_name: String,
    pub instances: u64,
    pub shallow_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HeapAnalysis {
    pub path: String,
    pub top: usize,
    pub total_instances: u64,
    pub total_shallow_bytes: u64,
    pub classes: Vec<HeapClassRow>,
}

#[derive(Default)]
struct AnalysisState {
    utf8: HashMap<Id, String>,
    load_classes: HashMap<Id, LoadClass>,
    instance_sizes: HashMap<Id, u32>,
    instance_count: HashMap<Id, u64>,
    instance_shallow: HashMap<Id, u64>,
    prim_array_count: HashMap<PrimitiveArrayType, u64>,
    prim_array_shallow: HashMap<PrimitiveArrayType, u64>,
}

pub fn analyze_hprof(path: &Path, top: usize) -> Result<HeapAnalysis> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mmap = unsafe { Mmap::map(&file).context("mmap hprof")? };
    let hprof = parse_hprof(&mmap[..]).map_err(|e| anyhow!("parse hprof: {:?}", e))?;

    let mut state = AnalysisState::default();
    let id_size = hprof.header().id_size();

    for record in hprof.records_iter() {
        let record = record.map_err(|e| anyhow!("record: {:?}", e))?;
        match record.tag() {
            RecordTag::Utf8 => {
                let u = record
                    .as_utf_8()
                    .ok_or_else(|| anyhow!("unexpected utf8 record"))?
                    .map_err(|e| anyhow!("utf8 body: {:?}", e))?;
                state.utf8.insert(
                    u.name_id(),
                    u.text_as_str()
                        .unwrap_or("(invalid UTF-8)")
                        .to_string(),
                );
            }
            RecordTag::LoadClass => {
                let lc = record
                    .as_load_class()
                    .ok_or_else(|| anyhow!("unexpected load class"))?
                    .map_err(|e| anyhow!("load class body: {:?}", e))?;
                state.load_classes.insert(lc.class_obj_id(), lc);
            }
            RecordTag::HeapDump | RecordTag::HeapDumpSegment => {
                let segment = record
                    .as_heap_dump_segment()
                    .ok_or_else(|| anyhow!("expected heap dump segment"))?
                    .map_err(|e| anyhow!("heap segment body: {:?}", e))?;
                for sub in segment.sub_records() {
                    let sub = sub.map_err(|e| anyhow!("subrecord: {:?}", e))?;
                    match sub {
                        SubRecord::Class(c) => {
                            state
                                .instance_sizes
                                .insert(c.obj_id(), c.instance_size_bytes());
                        }
                        SubRecord::Instance(instance) => {
                            let class_id = instance.class_obj_id();
                            *state.instance_count.entry(class_id).or_insert(0) += 1;
                            if let Some(sz) = state.instance_sizes.get(&class_id) {
                                *state.instance_shallow.entry(class_id).or_insert(0) +=
                                    *sz as u64;
                            }
                        }
                        SubRecord::ObjectArray(arr) => {
                            let class_id = arr.array_class_obj_id();
                            *state.instance_count.entry(class_id).or_insert(0) += 1;
                            let shallow = object_array_shallow(&arr, id_size);
                            *state.instance_shallow.entry(class_id).or_insert(0) += shallow;
                        }
                        SubRecord::PrimitiveArray(arr) => {
                            let ty = arr.primitive_type();
                            *state.prim_array_count.entry(ty).or_insert(0) += 1;
                            *state.prim_array_shallow.entry(ty).or_insert(0) +=
                                primitive_array_shallow(&arr);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    let mut rows = Vec::new();

    for (class_id, count) in &state.instance_count {
        let name = class_name(&state, *class_id);
        let shallow = state.instance_shallow.get(class_id).copied().unwrap_or(0);
        rows.push(HeapClassRow {
            class_name: name,
            instances: *count,
            shallow_bytes: shallow,
        });
    }

    for (ty, count) in &state.prim_array_count {
        rows.push(HeapClassRow {
            class_name: primitive_array_type_name(*ty).to_string(),
            instances: *count,
            shallow_bytes: state.prim_array_shallow.get(ty).copied().unwrap_or(0),
        });
    }

    rows.sort_by(|a, b| b.shallow_bytes.cmp(&a.shallow_bytes));
    let total_instances: u64 = rows.iter().map(|r| r.instances).sum();
    let total_shallow_bytes: u64 = rows.iter().map(|r| r.shallow_bytes).sum();
    rows.truncate(top);

    Ok(HeapAnalysis {
        path: path.display().to_string(),
        top,
        total_instances,
        total_shallow_bytes,
        classes: rows,
    })
}

fn class_name(state: &AnalysisState, class_obj_id: Id) -> String {
    state
        .load_classes
        .get(&class_obj_id)
        .and_then(|lc| state.utf8.get(&lc.class_name_id()))
        .cloned()
        .unwrap_or_else(|| "(unknown)".to_string())
}

fn object_array_shallow(arr: &ObjectArray<'_>, id_size: IdSize) -> u64 {
    let n = arr.elements(id_size).count() as u64;
    n * id_size_bytes(id_size) as u64 + 16
}

fn id_size_bytes(id_size: IdSize) -> usize {
    match id_size {
        IdSize::U32 => 4,
        IdSize::U64 => 8,
    }
}

fn primitive_array_shallow(arr: &PrimitiveArray<'_>) -> u64 {
    let elem = primitive_element_size(arr.primitive_type());
    let n = primitive_array_len(arr) as u64;
    n * elem + 16
}

fn primitive_element_size(ty: PrimitiveArrayType) -> u64 {
    match ty {
        PrimitiveArrayType::Boolean => 1,
        PrimitiveArrayType::Byte => 1,
        PrimitiveArrayType::Char => 2,
        PrimitiveArrayType::Short => 2,
        PrimitiveArrayType::Int => 4,
        PrimitiveArrayType::Float => 4,
        PrimitiveArrayType::Long => 8,
        PrimitiveArrayType::Double => 8,
    }
}

fn primitive_array_len(arr: &PrimitiveArray<'_>) -> usize {
    if let Some(it) = arr.booleans() {
        return it.count();
    }
    if let Some(it) = arr.bytes() {
        return it.count();
    }
    if let Some(it) = arr.chars() {
        return it.count();
    }
    if let Some(it) = arr.shorts() {
        return it.count();
    }
    if let Some(it) = arr.ints() {
        return it.count();
    }
    if let Some(it) = arr.floats() {
        return it.count();
    }
    if let Some(it) = arr.longs() {
        return it.count();
    }
    if let Some(it) = arr.doubles() {
        return it.count();
    }
    0
}

fn primitive_array_type_name(ty: PrimitiveArrayType) -> &'static str {
    match ty {
        PrimitiveArrayType::Boolean => "[Z",
        PrimitiveArrayType::Byte => "[B",
        PrimitiveArrayType::Char => "[C",
        PrimitiveArrayType::Short => "[S",
        PrimitiveArrayType::Int => "[I",
        PrimitiveArrayType::Float => "[F",
        PrimitiveArrayType::Long => "[J",
        PrimitiveArrayType::Double => "[D",
    }
}