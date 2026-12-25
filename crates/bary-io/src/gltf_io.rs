use crate::IoError;
use bary_geo::{TriMesh, Vertex};
use bary_math::{Quat, Transform, Vec2, Vec3};
use bary_scene::{Entity, EntityId, MaterialId, PbrMaterial, Scene, TextureData, TextureId};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

/// Import a glTF 2.0 (`.glb` or `.gltf`) asset into `scene`, preserving hierarchy, meshes, PBR materials & textures.
pub fn import_gltf(scene: &mut Scene, path: &Path) -> Result<Vec<EntityId>, IoError> {
    let (doc, buffers, images) = gltf::import(path).map_err(|e| IoError::Gltf(e.to_string()))?;

    // Import embedded/external images
    let mut img_map: HashMap<usize, TextureId> = HashMap::new();
    for (idx, img) in images.iter().enumerate() {
        let rgba = image_data_to_rgba8(img);
        let tex_id = scene.add_texture(TextureData {
            id: TextureId(0),
            name: format!("GltfTexture_{idx}"),
            width: img.width,
            height: img.height,
            srgb: true,
            pixels: rgba,
            generation: 1,
        });
        img_map.insert(idx, tex_id);
    }

    // Import materials
    let mut mat_map: HashMap<usize, MaterialId> = HashMap::new();
    for mat in doc.materials() {
        let pbr = mat.pbr_metallic_roughness();
        let albedo_texture = pbr
            .base_color_texture()
            .and_then(|info| img_map.get(&info.texture().source().index()).copied());
        let normal_texture = mat
            .normal_texture()
            .and_then(|info| img_map.get(&info.texture().source().index()).copied());
        let mr_texture = pbr
            .metallic_roughness_texture()
            .and_then(|info| img_map.get(&info.texture().source().index()).copied());
        let emissive = mat.emissive_factor();
        let emissive_strength = if emissive[0] > 0.0 || emissive[1] > 0.0 || emissive[2] > 0.0 {
            1.0
        } else {
            0.0
        };
        let pbr_mat = PbrMaterial {
            id: MaterialId(0),
            name: mat
                .name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("GltfMaterial_{}", mat.index().unwrap_or(0))),
            base_color: pbr.base_color_factor(),
            metallic: pbr.metallic_factor(),
            roughness: pbr.roughness_factor().clamp(0.02, 1.0),
            emissive,
            emissive_strength,
            ior: 1.5,
            transmission: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.1,
            double_sided: mat.double_sided(),
            albedo_texture,
            normal_texture,
            metallic_roughness_texture: mr_texture,
            emissive_texture: None,
            shader_graph: None,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        };
        let mid = scene.add_material(pbr_mat);
        if let Some(idx) = mat.index() {
            mat_map.insert(idx, mid);
        }
    }

    let default_mat = scene.materials.keys().next().copied();
    let mut created = Vec::new();

    for gltf_scene in doc.scenes() {
        for node in gltf_scene.nodes() {
            import_node(
                scene,
                &node,
                None,
                &buffers,
                &mat_map,
                default_mat,
                &mut created,
            );
        }
    }

    scene.bump_version();
    Ok(created)
}

fn import_node(
    scene: &mut Scene,
    node: &gltf::Node,
    parent: Option<EntityId>,
    buffers: &[gltf::buffer::Data],
    mat_map: &HashMap<usize, MaterialId>,
    default_mat: Option<MaterialId>,
    created: &mut Vec<EntityId>,
) {
    let (t, r, s) = node.transform().decomposed();
    let transform = Transform::from_trs(
        Vec3::from_array(t),
        Quat::from_xyzw(r[0], r[1], r[2], r[3]),
        Vec3::from_array(s),
    );
    let node_name = node
        .name()
        .map(|n| n.to_string())
        .unwrap_or_else(|| format!("GltfNode_{}", node.index()));

    let mut this_entity_id: Option<EntityId> = None;

    if let Some(mesh) = node.mesh() {
        let primitives: Vec<_> = mesh.primitives().collect();
        for (pidx, prim) in primitives.iter().enumerate() {
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let Some(pos_iter) = reader.read_positions() else {
                continue;
            };
            let positions: Vec<[f32; 3]> = pos_iter.collect();
            let normals: Vec<[f32; 3]> = reader
                .read_normals()
                .map(|it| it.collect())
                .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);
            let uvs: Vec<[f32; 2]> = reader
                .read_tex_coords(0)
                .map(|tc| tc.into_f32().collect())
                .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);
            let indices: Vec<u32> = reader
                .read_indices()
                .map(|ri| ri.into_u32().collect())
                .unwrap_or_else(|| (0..positions.len() as u32).collect());

            let vertices: Vec<Vertex> = (0..positions.len())
                .map(|i| {
                    Vertex::new(
                        Vec3::from_array(positions[i]),
                        Vec3::from_array(normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0])),
                        Vec2::from_array(uvs.get(i).copied().unwrap_or([0.0, 0.0])),
                    )
                })
                .collect();

            let had_normals = reader.read_normals().is_some();
            let mut tri_mesh = TriMesh::from_parts(vertices, indices);
            if !had_normals {
                tri_mesh.recompute_normals();
            }

            let name = if primitives.len() == 1 {
                node_name.clone()
            } else {
                format!("{node_name}_prim{pidx}")
            };
            let mesh_id = scene.add_mesh(format!("{name}_Mesh"), tri_mesh);
            let mat_id = prim
                .material()
                .index()
                .and_then(|idx| mat_map.get(&idx).copied())
                .or(default_mat);

            let eid = scene.alloc_entity_id();
            scene.entities.insert(
                eid,
                Entity {
                    id: eid,
                    name,
                    parent,
                    transform,
                    mesh_id: Some(mesh_id),
                    material_id: mat_id,
                    primitive: None,
                    geo_node_graph: None,
                    rig: None,
                    rigid_body: None,
                    cloth: None,
                    visible: true,
                    locked: false,
                    tags: vec!["imported".into(), "gltf".into()],
                    metadata: serde_json::Value::Null,
                },
            );
            created.push(eid);
            if this_entity_id.is_none() {
                this_entity_id = Some(eid);
            }
        }
    } else {
        // Empty hierarchy transform node
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: node_name,
                parent,
                transform,
                mesh_id: None,
                material_id: None,
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec!["imported".into(), "group".into()],
                metadata: serde_json::Value::Null,
            },
        );
        created.push(eid);
        this_entity_id = Some(eid);
    }

    let child_parent = this_entity_id.or(parent);
    for child in node.children() {
        import_node(
            scene,
            &child,
            child_parent,
            buffers,
            mat_map,
            default_mat,
            created,
        );
    }
}

fn image_data_to_rgba8(img: &gltf::image::Data) -> Vec<u8> {
    match img.format {
        gltf::image::Format::R8G8B8A8 => img.pixels.clone(),
        gltf::image::Format::R8G8B8 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for rgb in img.pixels.chunks_exact(3) {
                out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            out
        }
        gltf::image::Format::R8 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for &g in &img.pixels {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        gltf::image::Format::R8G8 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for rg in img.pixels.chunks_exact(2) {
                out.extend_from_slice(&[rg[0], rg[1], 0, 255]);
            }
            out
        }
        _ => vec![255u8; (img.width * img.height * 4) as usize],
    }
}

/// Export all visible entities, PBR materials, and embedded textures in `scene` to a self-contained binary glTF 2.0 (`.glb`).
pub fn export_glb(scene: &Scene, path: &Path) -> Result<(), IoError> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let mut gltf_images = Vec::new();
    let mut gltf_textures = Vec::new();
    let mut gltf_materials = Vec::new();
    let mut gltf_meshes = Vec::new();
    let mut gltf_nodes = Vec::new();

    let align4 = |buf: &mut Vec<u8>| {
        while buf.len() % 4 != 0 {
            buf.push(0);
        }
    };

    // 1. Pack textures as embedded PNG buffer views
    let mut tex_idx_map: HashMap<TextureId, usize> = HashMap::new();
    for (&tid, tex) in &scene.textures {
        let mut png_bytes = Vec::new();
        if let Some(img_buf) =
            image::RgbaImage::from_raw(tex.width, tex.height, tex.pixels.clone())
        {
            let mut cursor = std::io::Cursor::new(&mut png_bytes);
            if img_buf
                .write_to(&mut cursor, image::ImageFormat::Png)
                .is_ok()
            {
                align4(&mut bin);
                let byte_offset = bin.len();
                bin.extend_from_slice(&png_bytes);
                let bv_idx = buffer_views.len();
                buffer_views.push(json!({
                    "buffer": 0,
                    "byteOffset": byte_offset,
                    "byteLength": png_bytes.len(),
                }));
                let img_idx = gltf_images.len();
                gltf_images.push(json!({
                    "name": tex.name,
                    "mimeType": "image/png",
                    "bufferView": bv_idx,
                }));
                let t_idx = gltf_textures.len();
                gltf_textures.push(json!({ "source": img_idx }));
                tex_idx_map.insert(tid, t_idx);
            }
        }
    }

    // 2. Pack PBR materials
    let mut mat_idx_map: HashMap<MaterialId, usize> = HashMap::new();
    for (&mid, mat) in &scene.materials {
        let mut pbr = json!({
            "baseColorFactor": mat.base_color,
            "metallicFactor": mat.metallic,
            "roughnessFactor": mat.roughness,
        });
        if let Some(tid) = mat.albedo_texture {
            if let Some(&t_idx) = tex_idx_map.get(&tid) {
                pbr["baseColorTexture"] = json!({ "index": t_idx });
            }
        }
        let mut mat_obj = json!({
            "name": mat.name,
            "pbrMetallicRoughness": pbr,
            "emissiveFactor": [
                (mat.emissive[0] * mat.emissive_strength).clamp(0.0, 1.0),
                (mat.emissive[1] * mat.emissive_strength).clamp(0.0, 1.0),
                (mat.emissive[2] * mat.emissive_strength).clamp(0.0, 1.0),
            ],
            "doubleSided": mat.double_sided,
        });
        if let Some(tid) = mat.normal_texture {
            if let Some(&t_idx) = tex_idx_map.get(&tid) {
                mat_obj["normalTexture"] = json!({ "index": t_idx });
            }
        }
        let idx = gltf_materials.len();
        gltf_materials.push(mat_obj);
        mat_idx_map.insert(mid, idx);
    }

    // 3. Pack visible entities + meshes
    let mut root_nodes = Vec::new();
    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let Some(mid) = ent.mesh_id else { continue };
        let Some(asset) = scene.meshes.get(&mid) else {
            continue;
        };
        let mesh = &asset.mesh;
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            continue;
        }

        // Positions
        let mut pos_min = [f32::INFINITY; 3];
        let mut pos_max = [f32::NEG_INFINITY; 3];
        align4(&mut bin);
        let pos_off = bin.len();
        for v in &mesh.vertices {
            for k in 0..3 {
                pos_min[k] = pos_min[k].min(v.position[k]);
                pos_max[k] = pos_max[k].max(v.position[k]);
            }
            bin.extend_from_slice(bytemuck::bytes_of(&v.position));
        }
        let pos_bv = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": pos_off,
            "byteLength": mesh.vertices.len() * 12,
            "target": 34962
        }));
        let pos_acc = accessors.len();
        accessors.push(json!({
            "bufferView": pos_bv,
            "componentType": 5126,
            "count": mesh.vertices.len(),
            "type": "VEC3",
            "min": pos_min,
            "max": pos_max,
        }));

        // Normals
        align4(&mut bin);
        let norm_off = bin.len();
        for v in &mesh.vertices {
            bin.extend_from_slice(bytemuck::bytes_of(&v.normal));
        }
        let norm_bv = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": norm_off,
            "byteLength": mesh.vertices.len() * 12,
            "target": 34962
        }));
        let norm_acc = accessors.len();
        accessors.push(json!({
            "bufferView": norm_bv,
            "componentType": 5126,
            "count": mesh.vertices.len(),
            "type": "VEC3",
        }));

        // UVs
        align4(&mut bin);
        let uv_off = bin.len();
        for v in &mesh.vertices {
            bin.extend_from_slice(bytemuck::bytes_of(&v.uv));
        }
        let uv_bv = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": uv_off,
            "byteLength": mesh.vertices.len() * 8,
            "target": 34962
        }));
        let uv_acc = accessors.len();
        accessors.push(json!({
            "bufferView": uv_bv,
            "componentType": 5126,
            "count": mesh.vertices.len(),
            "type": "VEC2",
        }));

        // Indices (u32)
        align4(&mut bin);
        let idx_off = bin.len();
        bin.extend_from_slice(bytemuck::cast_slice(&mesh.indices));
        let idx_bv = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": idx_off,
            "byteLength": mesh.indices.len() * 4,
            "target": 34963
        }));
        let idx_acc = accessors.len();
        accessors.push(json!({
            "bufferView": idx_bv,
            "componentType": 5125,
            "count": mesh.indices.len(),
            "type": "SCALAR",
        }));

        let mut prim = json!({
            "attributes": {
                "POSITION": pos_acc,
                "NORMAL": norm_acc,
                "TEXCOORD_0": uv_acc,
            },
            "indices": idx_acc,
        });
        if let Some(mat_id) = ent.material_id {
            if let Some(&m_idx) = mat_idx_map.get(&mat_id) {
                prim["material"] = json!(m_idx);
            }
        }
        let mesh_idx = gltf_meshes.len();
        gltf_meshes.push(json!({
            "name": asset.name,
            "primitives": [prim],
        }));

        let world_tf = Transform::from_mat4(scene.world_matrix(eid));
        let node_idx = gltf_nodes.len();
        gltf_nodes.push(json!({
            "name": ent.name,
            "mesh": mesh_idx,
            "translation": world_tf.translation.to_array(),
            "rotation": [
                world_tf.rotation.x,
                world_tf.rotation.y,
                world_tf.rotation.z,
                world_tf.rotation.w,
            ],
            "scale": world_tf.scale.to_array(),
        }));
        root_nodes.push(node_idx);
    }

    align4(&mut bin);

    let mut gltf_doc = json!({
        "asset": {
            "version": "2.0",
            "generator": "Bary Studio glTF 2.0 Exporter",
        },
        "scene": 0,
        "scenes": [{ "name": scene.name, "nodes": root_nodes }],
        "nodes": gltf_nodes,
        "meshes": gltf_meshes,
        "materials": gltf_materials,
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{ "byteLength": bin.len() }],
    });
    if !gltf_images.is_empty() {
        gltf_doc["images"] = json!(gltf_images);
        gltf_doc["textures"] = json!(gltf_textures);
    }

    let mut json_bytes = serde_json::to_vec(&gltf_doc)?;
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }

    let total_length = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_length);
    // GLB header: magic, version=2, total length
    glb.extend_from_slice(&0x46546C67u32.to_le_bytes());
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_length as u32).to_le_bytes());
    // JSON chunk
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
    glb.extend_from_slice(&json_bytes);
    // BIN chunk
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
    glb.extend_from_slice(&bin);

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, glb)?;
    Ok(())
}
