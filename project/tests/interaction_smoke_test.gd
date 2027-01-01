extends SceneTree

const FIXTURE = "res://tests/fixtures/synthetic_interaction.g_chunk_pc"
const OBJECT_PICK_LAYER = 1 << 20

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

func current_inspector(type_name: String) -> Node:
	return first_of_class(editor, type_name)

func open_fixture() -> void:
	editor.on_open_file_selected(ProjectSettings.globalize_path(FIXTURE))
	await frames(6)

func browser_button(type_name: String, index: int) -> Button:
	var browser = first_of_class(editor, type_name)
	if browser == null or index >= browser.get_child_count():
		return null
	return browser.get_child(index) as Button

func finish() -> void:
	print("INTERACTION_SMOKE failures=", failures.size())
	editor.queue_free()
	await frames(2)
	quit(0 if failures.is_empty() else 1)

func test_picking_fallback() -> void:
	var objects: Array = []
	var lights: Array = []
	collect_class(editor, "Sr2Object", objects)
	collect_class(editor, "Sr2Light", lights)
	check(objects.size() == 1, "interaction fixture object count changed")
	check(lights.size() == 2, "interaction fixture light count changed")
	if objects.is_empty() or lights.is_empty():
		return

	var object = objects[0]
	var light = lights[0]
	var mesh = object.get_node_or_null("mesh")
	check(mesh != null, "interaction fixture object mesh is missing")
	if mesh == null:
		return
	var old_picker = mesh.get_node_or_null("object_picker")
	var old_layer := 0
	if old_picker != null:
		old_layer = old_picker.collision_layer
		old_picker.collision_layer = 0

	# Keep the object's collider active while making its visual hierarchy
	# invisible. The light behind it must still be pickable.
	mesh.visible = false
	var blocker := StaticBody3D.new()
	blocker.name = "invisible_test_blocker"
	blocker.collision_layer = OBJECT_PICK_LAYER
	blocker.collision_mask = 0
	mesh.add_child(blocker)
	var box := BoxShape3D.new()
	box.size = Vector3(2.0, 2.0, 0.2)
	var collision := CollisionShape3D.new()
	collision.shape = box
	blocker.add_child(collision)
	blocker.global_position = Vector3(0.0, 0.0, 2.0)
	light.global_position = Vector3.ZERO
	light.visible = true
	var sprite = light.get_node_or_null("sprite")
	if sprite != null:
		sprite.visible = true

	var rig = first_of_class(editor, "CameraRigOrbit")
	var camera = first_of_class(editor, "Camera3D")
	check(rig != null and camera != null, "interaction fixture camera is missing")
	if rig == null or camera == null:
		return
	rig.set_process(false)
	camera.global_position = Vector3(0.0, 0.0, 10.0)
	camera.look_at(Vector3.ZERO, Vector3.UP)
	await frames(3)
	await physics_frame
	await frames(2)
	editor.deselect()
	await frames(2)
	var screen = camera.unproject_position(Vector3.ZERO)
	rig.emit_signal("viewport_clicked", screen)
	await frames(4)

	check(current_inspector("LightInspector") != null, "invisible object blocked the visible light pick")
	check(browser_button("LightBrowser", 0) != null and browser_button("LightBrowser", 0).button_pressed, "fallback pick did not select the light browser row")

	if old_picker != null:
		old_picker.collision_layer = old_layer
	blocker.queue_free()
	mesh.visible = true

func test_selection_and_inspector() -> void:
	await open_fixture()
	var materials: Array = []
	collect_class(editor, "MaterialBrowser", materials)
	check(materials.size() == 1, "material browser is missing")
	check(materials.size() == 1 and materials[0].get_child_count() == 1, "synthetic material row is missing")

	inspect_light_at(0)
	await frames(3)
	var light_inspector = current_inspector("LightInspector")
	check(light_inspector != null, "light inspector was not created")
	check(browser_button("LightBrowser", 0) != null and browser_button("LightBrowser", 0).button_pressed, "light browser row was not selected")

	if light_inspector != null:
		editor.inspect_material(0)
		check(light_inspector.get_parent() == null, "old light inspector remained attached after material inspection")
	await frames(3)
	check(current_inspector("LightInspector") == null, "light inspector survived material inspection")
	check(current_inspector("MaterialInspector") != null, "material inspector was not created")
	check(browser_button("MaterialBrowser", 0) != null and browser_button("MaterialBrowser", 0).button_pressed, "material browser row was not selected")
	check(browser_button("LightBrowser", 0) != null and not browser_button("LightBrowser", 0).button_pressed, "light browser row stayed selected with a material")
	var gizmo = first_of_class(editor, "Gizmo3D")
	await frames(2)
	check(gizmo != null and not gizmo.visible, "material selection left the light gizmo active")

	var material_inspector = current_inspector("MaterialInspector")
	if material_inspector != null:
		editor.inspect_object(0)
		check(material_inspector.get_parent() == null, "old material inspector remained attached after object inspection")
	await frames(3)
	check(current_inspector("MaterialInspector") == null, "material inspector survived object inspection")
	check(browser_button("ObjectBrowser", 0) != null and browser_button("ObjectBrowser", 0).button_pressed, "object browser row was not selected")
	check(browser_button("MaterialBrowser", 0) != null and not browser_button("MaterialBrowser", 0).button_pressed, "material browser row stayed selected with an object")

	inspect_light_at(1)
	await frames(3)
	check(current_inspector("LightInspector") != null, "light inspector was not restored")
	check(browser_button("LightBrowser", 1) != null and browser_button("LightBrowser", 1).button_pressed, "second light browser row was not selected")
	check(browser_button("ObjectBrowser", 0) != null and not browser_button("ObjectBrowser", 0).button_pressed, "object browser row stayed selected with a light")

func test_gizmo_cancel_on_inspector_edit() -> void:
	await open_fixture()
	var lights: Array = []
	collect_class(editor, "Sr2Light", lights)
	var gizmo = first_of_class(editor, "Gizmo3D")
	var rig = first_of_class(editor, "CameraRigOrbit")
	var camera = first_of_class(editor, "Camera3D")
	check(lights.size() == 2 and gizmo != null and rig != null and camera != null, "gizmo test scene is incomplete")
	if lights.size() < 2 or gizmo == null or rig == null or camera == null:
		return

	inspect_light_at(1)
	await frames(3)
	editor.copy_light_params()
	inspect_light_at(0)
	await frames(4)
	await physics_frame
	var light = lights[0]
	var original = light.global_position
	rig.set_process(false)
	camera.global_position = original + Vector3(0.0, 5.0, 10.0)
	camera.look_at(original, Vector3.UP)
	await frames(3)
	await physics_frame
	check(gizmo.visible, "light gizmo is not visible for cancellation test")
	var handle_world = gizmo.global_transform * Vector3(0.0, 0.6, 0.0)
	var handle_screen = camera.unproject_position(handle_world)
	var desired_screen = camera.unproject_position(handle_world + Vector3(0.0, 2.0, 0.0))
	rig.emit_signal("viewport_mouse_moved", handle_screen)
	await frames(2)
	rig.emit_signal("viewport_clicked", handle_screen)
	await frames(2)
	rig.emit_signal("viewport_mouse_moved", desired_screen)
	await frames(3)
	var preview = light.global_position
	check(preview.distance_to(original) > 0.05, "gizmo drag did not start for cancellation test")

	var inspector = current_inspector("LightInspector")
	check(inspector != null, "inspector missing during gizmo cancellation test")
	if inspector != null:
		inspector.set_number(9.0, 3)
	await frames(3)
	check(light.global_position.distance_to(original) < 0.05, "inspector edit did not cancel the active gizmo drag")
	rig.emit_signal("viewport_mouse_released", desired_screen)
	await frames(3)
	check(light.global_position.distance_to(original) < 0.05, "cancelled drag was committed on mouse release")

	# Paste is another replacement edit and must cancel a new drag as well.
	await frames(2)
	await physics_frame
	handle_world = gizmo.global_transform * Vector3(0.0, 0.6, 0.0)
	handle_screen = camera.unproject_position(handle_world)
	desired_screen = camera.unproject_position(handle_world + Vector3(0.0, 2.0, 0.0))
	rig.emit_signal("viewport_mouse_moved", handle_screen)
	await frames(2)
	rig.emit_signal("viewport_clicked", handle_screen)
	await frames(2)
	rig.emit_signal("viewport_mouse_moved", desired_screen)
	await frames(3)
	check(light.global_position.distance_to(original) > 0.05, "second gizmo drag did not start for paste cancellation test")
	editor.paste_light_params()
	await frames(3)
	check(light.global_position.distance_to(original) < 0.05, "paste did not cancel the active gizmo drag")
	rig.emit_signal("viewport_mouse_released", desired_screen)
	await frames(3)
	check(light.global_position.distance_to(original) < 0.05, "drag cancelled by paste was committed on mouse release")

func run() -> void:
	root.size = Vector2i(1280, 720)
	await frames(2)
	editor = (load("res://scenes/chonker_scene.tscn") as PackedScene).instantiate()
	root.add_child(editor)
	await frames(3)
	await open_fixture()
	await test_picking_fallback()
	await test_selection_and_inspector()
	await test_gizmo_cancel_on_inspector_edit()
	await finish()
