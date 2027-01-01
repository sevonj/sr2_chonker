extends SceneTree

const FIXTURE = "res://tests/fixtures/synthetic_chunk.g_chunk_pc"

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

func first_of_class(node: Node, type_name: String) -> Node:
	var result: Array = []
	collect_class(node, type_name, result)
	return result[0] if not result.is_empty() else null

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
	return first_of_class(editor, "LightInspector")

func text_edit(inspector: Node, node_name: String) -> LineEdit:
	if inspector == null:
		return null
	var edits: Array = []
	collect_class(inspector, "LineEdit", edits)
	for edit in edits:
		if edit.name == node_name:
			return edit
	return null

func current_light_name() -> String:
	var edit = text_edit(current_inspector(), "set_light_name")
	return edit.text if edit != null else ""

func gizmo_mode() -> String:
	var gizmo = first_of_class(editor, "Gizmo3D")
	if gizmo == null:
		return "missing"
	var translate = gizmo.get_node_or_null("body_rod_x")
	var rotate = gizmo.get_node_or_null("body_rotate_x")
	if translate != null and translate.collision_layer != 0:
		return "translate"
	if rotate != null and rotate.collision_layer != 0:
		return "rotate"
	return "unknown"

func move_mouse(position: Vector2) -> void:
	var event := InputEventMouseMotion.new()
	event.position = position
	event.global_position = position
	Input.parse_input_event(event)

func send_key(keycode: int, ctrl: bool = false, shift: bool = false) -> void:
	var event := InputEventKey.new()
	event.keycode = keycode
	event.physical_keycode = keycode
	event.pressed = true
	event.ctrl_pressed = ctrl
	event.shift_pressed = shift
	Input.parse_input_event(event)
	await frames(2)
	var release := InputEventKey.new()
	release.keycode = keycode
	release.physical_keycode = keycode
	release.pressed = false
	release.ctrl_pressed = ctrl
	release.shift_pressed = shift
	Input.parse_input_event(release)
	await frames(2)

func finish() -> void:
	print("SHORTCUT_SMOKE failures=", failures.size())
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

	inspect_light_at(0)
	await frames(3)
	var source = current_inspector()
	var source_name = text_edit(source, "set_light_name")
	check(source_name != null, "source light name field is missing")
	if source_name == null:
		await finish()
		return
	source.set_light_name("shortcut_source")
	inspect_light_at(0)
	await frames(3)
	editor.copy_light_params()

	inspect_light_at(1)
	await frames(3)
	var target = current_inspector()
	var target_name = text_edit(target, "set_light_name")
	check(target_name != null, "target light name field is missing")
	if target_name == null:
		await finish()
		return
	target.set_light_name("shortcut_target")
	inspect_light_at(1)
	await frames(3)
	target = current_inspector()
	target_name = text_edit(target, "set_light_name")

	var container = first_of_class(editor, "SubViewportContainer")
	check(container != null, "viewport container is missing")
	if container == null:
		await finish()
		return
	var viewport_center = container.get_global_rect().get_center()
	move_mouse(viewport_center)
	await frames(2)
	target_name.grab_focus()
	await frames(2)
	check(editor.get_viewport().gui_get_focus_owner() == target_name, "could not focus the inspector text field")

	await send_key(KEY_R, true)
	check(gizmo_mode() == "translate", "R changed the gizmo mode while a text field had focus")
	await send_key(KEY_O, true)
	check(not editor.get_node("open_file_dialog").visible, "Ctrl+O opened a dialog while a text field had focus")

	editor.get_viewport().gui_release_focus()
	move_mouse(viewport_center)
	await frames(2)
	await send_key(KEY_R, true)
	check(gizmo_mode() == "rotate", "R did not change the gizmo mode with viewport focus and pointer")
	await send_key(KEY_V, true)
	check(current_light_name() == "shortcut_source", "Ctrl+V did not paste with viewport focus and pointer")

	inspect_light_at(1)
	await frames(3)
	var target_again = current_inspector()
	var target_again_name = text_edit(target_again, "set_light_name")
	if target_again_name != null:
		target_again.set_light_name("shortcut_target_again")
	inspect_light_at(1)
	await frames(3)
	editor.get_viewport().gui_release_focus()
	move_mouse(Vector2(4.0, 4.0))
	await frames(2)
	await send_key(KEY_V, true)
	check(current_light_name() == "shortcut_target_again", "Ctrl+V pasted while the pointer was outside the viewport")
	move_mouse(viewport_center)
	await frames(2)
	await send_key(KEY_V, true)
	check(current_light_name() == "shortcut_source", "Ctrl+V did not paste after returning the pointer to the viewport")

	editor.get_viewport().gui_release_focus()
	await send_key(KEY_O, true)
	check(editor.get_node("open_file_dialog").visible, "Ctrl+O did not open the file dialog with no text focus")
	editor.get_node("open_file_dialog").hide()
	await frames(2)
	await finish()
