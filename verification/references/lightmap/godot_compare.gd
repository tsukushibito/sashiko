@tool
extends EditorPlugin

# Godot 4.6.3 exposes Bake Lightmaps through its editor plugin.
func _enter_tree() -> void:
	run.call_deferred()

func chart_mesh(c: Dictionary, density: float, direct: bool) -> ArrayMesh:
	var vertices := PackedVector3Array()
	var normals := PackedVector3Array()
	var uvs := PackedVector2Array()
	for i in range(c.vertices.size()):
		# Godot front faces use clockwise winding.
		var j := i - i % 3 + [0, 2, 1][i % 3] as int
		var p: Array = c.vertices[j]
		vertices.append(Vector3(p[0], p[1], p[2]))
		var n: Array = c.normals[j] if c.has("normals") else c.normal
		normals.append(Vector3(n[0], n[1], n[2]))
		uvs.append(Vector2(c.uv[j][0], c.uv[j][1]))
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = vertices
	arrays[Mesh.ARRAY_NORMAL] = normals
	arrays[Mesh.ARRAY_TEX_UV] = uvs
	arrays[Mesh.ARRAY_TEX_UV2] = uvs
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
	mesh.lightmap_size_hint = Vector2i(maxi(4, roundi(c.extent[0] * density)), maxi(4, roundi(c.extent[1] * density)))
	var mat := StandardMaterial3D.new()
	mat.albedo_color = Color.BLACK if direct else Color(c.diffuse[0], c.diffuse[1], c.diffuse[2]).linear_to_srgb()
	mat.metallic_specular = 0
	mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	if c.emission.max() > 0:
		mat.emission_enabled = true
		mat.emission = Color.WHITE
		mat.emission_energy_multiplier = c.emission.max()
	mesh.surface_set_material(0, mat)
	return mesh

func fail(message: String) -> void:
	push_error(message)
	get_tree().quit(1)

func run() -> void:
	var root := EditorInterface.get_edited_scene_root()
	for i in range(600):
		if root != null and not EditorInterface.get_resource_filesystem().is_scanning():
			break
		await get_tree().process_frame
		root = EditorInterface.get_edited_scene_root()
	if root == null:
		fail("missing benchmark scene")
		return
	var job: Dictionary = JSON.parse_string(FileAccess.get_file_as_string("res://job.json"))
	var start := Time.get_ticks_usec()
	for c in job.charts:
		var instance := MeshInstance3D.new()
		instance.name = c.name
		instance.mesh = chart_mesh(c, job.density, job.direct)
		instance.gi_mode = GeometryInstance3D.GI_MODE_STATIC
		root.add_child(instance)
		instance.owner = root
	var gi := LightmapGI.new()
	root.add_child(gi)
	gi.owner = root
	gi.bounces = 8
	gi.use_denoiser = false
	gi.quality = LightmapGI.BAKE_QUALITY_LOW
	gi.generate_probes_subdiv = LightmapGI.GENERATE_PROBES_DISABLED
	gi.environment_mode = LightmapGI.ENVIRONMENT_MODE_CUSTOM_COLOR
	gi.environment_custom_color = Color(job.sky[0], job.sky[1], job.sky[2])
	var empty := LightmapGIData.new()
	if ResourceSaver.save(empty, "res://bake.lmbake", ResourceSaver.FLAG_CHANGE_PATH) != OK:
		fail("cannot create output resource")
		return
	gi.light_data = empty
	empty.take_over_path("res://bake.lmbake")
	EditorInterface.edit_node(gi)
	await get_tree().process_frame
	var buttons := EditorInterface.get_base_control().find_children("*", "Button", true, false)
	var begin := Time.get_ticks_usec()
	for button in buttons:
		if button.text == "Bake Lightmaps" and not button.disabled:
			button.pressed.emit()
			break
	var end := Time.get_ticks_usec()
	if gi.light_data.get_user_count() == 0:
		for dialog in EditorInterface.get_base_control().find_children("*", "AcceptDialog", true, false):
			if dialog.visible:
				print(dialog.title, " ", dialog.dialog_text)
		fail("Bake Lightmaps returned no mesh data")
		return
	var users: Array = gi.light_data.get("user_data")
	var layer := -1
	var rect := Rect2()
	var lucy_mapping := {}
	for i in range(0, users.size(), 4):
		if str(users[i]).get_file() == "floor":
			rect = users[i + 1]
			layer = users[i + 2]
		if str(users[i]).get_file() == "Lucy":
			var region: Rect2 = users[i + 1]
			lucy_mapping = {"layer": users[i + 2], "rect": [region.position.x, region.position.y, region.size.x, region.size.y]}
	var pages := []
	var sources := []
	var textures := gi.light_data.lightmap_textures
	for index in textures.size():
		var texture: TextureLayered = textures[index]
		var file := "bake.exr" if textures.size() == 1 else "bake_%d.exr" % index
		sources.append([file, texture.get_layers()])
		for i in texture.get_layers():
			pages.append([texture.get_width(), texture.get_height()])
	if layer < 0 or layer >= pages.size():
		fail("missing floor layer")
		return
	var report := {"sources": sources, "pages": pages, "floor_layer": layer,
		"uv": [rect.position.x, rect.position.y, rect.size.x, rect.size.y],
		"top_origin": true, "gpu": RenderingServer.get_video_adapter_name(),
		"bake_seconds": (end-begin)/1e6, "prepare_and_bake_seconds": (end-start)/1e6}
	if not lucy_mapping.is_empty():
		report["lucy_mapping"] = lucy_mapping
	FileAccess.open("res://measurement.json", FileAccess.WRITE).store_string(JSON.stringify(report))
	print("Saved mesh mappings and timings")
	EditorInterface.get_selection().clear()
	EditorInterface.inspect_object(null)
	gi.light_data = null
	await get_tree().process_frame
	get_tree().quit()
