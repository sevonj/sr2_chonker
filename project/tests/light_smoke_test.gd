extends SceneTree

const FIXTURE = "res://tests/fixtures/synthetic_chunk.g_chunk_pc"
const OUTPUT_DIR = "user://phase1_light_smoke"
const OUTPUT = "user://phase1_light_smoke/chunk.chunk_pc"

var failures: Array[String] = []
var editor: Node

func _initialize() -> void:
	call_deferred("run")

func check(condition: bool, message: String) -> void:
	if not condition:
		failures.append(message)
		printerr("CHECK FAILED: ", message)

func frames(count: int) -> void:
	for i in range(count):
		await process_frame

func collect_class(node: Node, type_name: String, result: Array) -> void:
	if node.get_class() == type_name:
		result.append(node)
	for child in node.get_children():
		collect_class(child, type_name, result)

func inspect_light_at(index: int) -> void:
	var browsers: Array = []
	collect_class(editor, "LightBrowser", browsers)
	if browsers.is_empty() or index < 0 or index >= browsers[0].get_child_count():
		check(false, "light browser row out of range: " + str(index))
		return
	var button = browsers[0].get_child(index) as Button
	if button == null:
		check(false, "light browser row is not a button: " + str(index))
		return
	button.emit_signal("pressed")

func current_inspector() -> Node:
	var result: Array = []
	collect_class(editor, "LightInspector", result)
	return result[-1] if not result.is_empty() else null

func reopen(index: int) -> Node:
	inspect_light_at(index)
	await frames(3)
	return current_inspector()

func inspector_state(inspector: Node) -> Dictionary:
	var spins: Array = []
	var edits: Array = []
	var checks: Array = []
	var options: Array = []
	var colors: Array = []
	collect_class(inspector, "SpinBox", spins)
	collect_class(inspector, "LineEdit", edits)
	collect_class(inspector, "CheckBox", checks)
	collect_class(inspector, "OptionButton", options)
	collect_class(inspector, "ColorPicker", colors)
	var state = {
		"spins": [],
		"edits": [],
		"checks": [],
		"options": [],
		"colors": [],
	}
	for node in spins:
		state.spins.append(node.get_value())
	for node in edits:
		state.edits.append(node.text)
	for node in checks:
		state.checks.append(node.is_pressed())
	for node in options:
		state.options.append(node.get_selected())
	for node in colors:
		var color = node.get_pick_color()
		state.colors.append([color.r, color.g, color.b, color.a])
	return state

func text_edit(inspector: Node, node_name: String) -> LineEdit:
	var edits: Array = []
	collect_class(inspector, "LineEdit", edits)
	for edit in edits:
		if edit.name == node_name:
			return edit
	return null

func check_copied(source: Dictionary, before: Dictionary, after: Dictionary, label: String) -> void:
	check(source.edits == after.edits, label + ": text parameters were not copied")
	check(source.checks == after.checks, label + ": flags/block parameters were not copied")
	check(source.colors == after.colors, label + ": color was not copied")
	check(after.options.size() == before.options.size(), label + ": parent dropdown count changed")
	if after.options.size() == before.options.size() and not after.options.is_empty():
		check(after.options[0] == before.options[0], label + ": target parent was not preserved")
	check(after.spins.size() == before.spins.size(), label + ": numeric field count changed")
	for index in range(mini(3, mini(after.spins.size(), before.spins.size()))):
		check(abs(after.spins[index] - before.spins[index]) < 0.001, label + ": target position changed at " + str(index))
	for index in range(3, mini(source.spins.size(), after.spins.size())):
		# Rotation and spotlight direction are parent-relative. The dedicated
		# parent-aware test checks their converted values explicitly.
		if index in [3, 4, 5, 12, 13, 14]:
			continue
		check(abs(source.spins[index] - after.spins[index]) < 0.01, label + ": numeric parameter differs at " + str(index))

func test_parent_aware_paste() -> void:
	var source := await reopen(0)
	check(source != null, "parent-aware source inspector is missing")
	if source == null:
		return
	source.set_parent(0)
	await frames(3)
	source = await reopen(0)
	source.set_number(0.0, 13)
	source.set_number(0.0, 14)
	source.set_number(0.0, 15)
	source.set_number(-1.0, 7)
	source.set_number(0.0, 8)
	source.set_number(0.0, 9)
	await frames(2)
	source = await reopen(0)

	# This basis has rows [(0,-1,0), (1,0,0), (0,0,1)].
	# It maps Godot +X to +Y, giving a simple known-answer conversion.
	var parent_basis = Basis(
		Vector3(0.0, 1.0, 0.0),
		Vector3(-1.0, 0.0, 0.0),
		Vector3(0.0, 0.0, 1.0)
	)
	var objects: Array = []
	collect_class(editor, "Sr2Object", objects)
	check(not objects.is_empty(), "parent-aware fixture object is missing")
	if objects.is_empty():
		return
	var object_mesh = objects[0].get_node_or_null("mesh") as Node3D
	check(object_mesh != null, "parent-aware object mesh is missing")
	if object_mesh == null:
		return
	object_mesh.global_transform = Transform3D(parent_basis, object_mesh.global_position)
	await frames(2)

	# The source is unparented, so its parent basis is identity.
	editor.copy_light_params()
	var target := await reopen(1)
	check(target != null, "parent-aware target inspector is missing")
	if target == null:
		return
	target.set_parent(1)
	await frames(4)
	target = await reopen(1)
	var target_before := inspector_state(target)
	check(target_before.options[0] == 1, "parent-aware target parent was not set")
	var target_position: Array = target_before.spins.slice(0, 3)

	editor.paste_light_params()
	await frames(4)
	var target_after := inspector_state(current_inspector())
	check(target_after.options[0] == target_before.options[0], "paste changed the target parent")
	for index in range(3):
		check(abs(target_after.spins[index] - target_position[index]) < 0.001, "paste changed target position")

	# SR2 [-1,0,0] is Godot +X. Expressing that world direction in the
	# target parent requires the inverse parent rotation, giving Godot -Y
	# and therefore SR2 [0,-1,0] in the target parent frame.
	var expected_direction = [0.0, -1.0, 0.0]
	for index in range(3):
		check(abs(target_after.spins[12 + index] - expected_direction[index]) < 0.001, "spotlight direction was not converted into the target parent")

	# Identity source rows use the same inverse parent rotation. Godot's
	# default Euler order is YXZ.
	var expected_euler = parent_basis.inverse().orthonormalized().get_euler()
	for index in range(3):
		check(abs(target_after.spins[3 + index] - expected_euler[index]) < 0.01, "light rotation was not converted into the target parent")

func finish() -> void:
	print("LIGHT_SMOKE failures=", failures.size())
	editor.queue_free()
	await frames(2)
	quit(0 if failures.is_empty() else 1)

func run() -> void:
	root.size = Vector2i(1280, 720)
	await frames(2)
	editor = (load("res://scenes/chonker_scene.tscn") as PackedScene).instantiate()
	root.add_child(editor)
	await frames(3)
	editor.on_open_file_selected(ProjectSettings.globalize_path(FIXTURE))
	await frames(6)

	var objects: Array = []
	var lights: Array = []
	collect_class(editor, "Sr2Object", objects)
	collect_class(editor, "Sr2Light", lights)
	check(lights.size() == 2, "fixture light count changed")
	check(objects.size() == 1, "fixture object count changed")

	var nonempty = 0
	var empty = 0
	var pickers = 0
	for object in objects:
		var mesh_instance = object.get_node_or_null("mesh")
		if mesh_instance != null:
			for child in mesh_instance.get_children():
				if child is MeshInstance3D:
					if child.mesh != null and child.mesh.get_surface_count() > 0:
						nonempty += 1
					else:
						empty += 1
		if object.get_node_or_null("mesh/object_picker") != null:
			pickers += 1
	check(nonempty > 0, "fixture produced no mesh surfaces")
	check(empty == 0, "fixture produced empty mesh surfaces")
	check(pickers == objects.size(), "not every object has a picker")

	var lights_before_invalid_drops = lights.size()
	editor.on_files_dropped(PackedStringArray())
	editor.on_files_dropped(PackedStringArray([FIXTURE, FIXTURE]))
	await frames(3)
	var lights_after_invalid_drops: Array = []
	collect_class(editor, "Sr2Light", lights_after_invalid_drops)
	check(lights_after_invalid_drops.size() == lights_before_invalid_drops, "invalid file drops changed the open chunk")

	if lights.size() < 2 or objects.is_empty():
		await finish()
		return

	var source := await reopen(0)
	check(source != null, "source inspector is missing")
	if source == null:
		await finish()
		return

	source.set_light_name("phase1_copied")
	source.set_color(Color(0.11, 0.22, 0.33))
	source.set_number(0.25, 3)
	source.set_number(0.75, 4)
	source.set_number(0.5, 5)
	source.set_number(0.35, 11)
	source.set_number(0.85, 12)
	source.set_integer(7, 0)
	source.set_integer(-9, 2)
	source.set_keyframes("0.1, 0.25, 0.5")
	source.set_unkshorts("1, 2, 65535")
	source.set_unknown_array(true)
	source.set_unkshort_sign(true)
	source.set_flag(true, 64)
	await frames(2)
	source = await reopen(0)
	var source_state := inspector_state(source)
	check(text_edit(source, "set_light_name").text == "phase1_copied", "inspector did not refresh after editing")

	source.set_number(NAN, 3)
	source.set_number(-1.0, 3)
	source.set_integer(NAN, 0)
	source.set_keyframes("0.1, NaN, 0.5")
	await frames(2)
	source = await reopen(0)
	var after_invalid_input := inspector_state(source)
	check(after_invalid_input.spins == source_state.spins, "invalid numeric input changed light data")
	check(after_invalid_input.edits == source_state.edits, "invalid keyframes changed light data")
	editor.copy_light_params()

	var target := await reopen(1)
	check(target != null, "target inspector is missing")
	if target == null:
		await finish()
		return
	target.set_number(11.0, 0)
	target.set_number(12.0, 1)
	target.set_number(13.0, 2)
	target.set_parent(1)
	await frames(4)
	target = await reopen(1)
	var target_before := inspector_state(target)
	check(target_before.options[0] == 1, "target parent was not set")

	editor.paste_light_params()
	await frames(4)
	var target_after := inspector_state(current_inspector())
	check_copied(source_state, target_before, target_after, "paste")

	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(OUTPUT_DIR))
	editor.on_save_file_selected(ProjectSettings.globalize_path(OUTPUT))
	await frames(4)
	check(FileAccess.file_exists(ProjectSettings.globalize_path(OUTPUT)), "smoke test chunk was not saved")
	editor.on_open_file_selected(ProjectSettings.globalize_path(OUTPUT))
	await frames(6)
	var reloaded := await reopen(1)
	check(reloaded != null, "reloaded target inspector is missing")
	if reloaded != null:
		check_copied(source_state, target_before, inspector_state(reloaded), "save/reload")

	await test_parent_aware_paste()
	await finish()
