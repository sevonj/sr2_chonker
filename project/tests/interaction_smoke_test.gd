extends SceneTree

const FIXTURE = "res://tests/fixtures/synthetic_interaction.g_chunk_pc"
const WAVE_KILLER_FIXTURE = "res://tests/fixtures/synthetic_wave_killer.g_chunk_pc"
const OBJECT_PICK_LAYER = 1 << 20
const WAVE_KILLER_LAYER = 1 << 9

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

func button_named(node: Node, button_name: String) -> Button:
	var buttons: Array = []
	collect_class(node, "Button", buttons)
	for button in buttons:
		if button.name == button_name:
			return button
	return null

func reload_fixture() -> void:
	if editor.is_dirty():
		editor.request_reload()
		await frames(2)
		editor.on_unsaved_discard()
		await frames(6)
	else:
		await open_fixture()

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

func test_parent_tools() -> void:
	await reload_fixture()
	var objects: Array = []
	var lights: Array = []
	collect_class(editor, "Sr2Object", objects)
	collect_class(editor, "Sr2Light", lights)
	check(objects.size() == 1 and lights.size() == 2, "parent-tools fixture is incomplete")
	if objects.is_empty() or lights.size() < 2:
		return
	var light = lights[0]
	var object_mesh = objects[0].get_node_or_null("mesh") as Node3D
	check(object_mesh != null, "parent-tools object mesh is missing")
	if object_mesh == null:
		return
	var primary_mesh = object_mesh.get_node_or_null("submeshinst_a") as MeshInstance3D
	check(primary_mesh != null and primary_mesh.get_layer_mask() == 1, "primary object geometry is not on the Geometry layer")

	inspect_light_at(0)
	await frames(3)
	var inspector = current_inspector("LightInspector")
	check(inspector != null, "parent-tools inspector is missing")
	if inspector == null:
		return
	check(button_named(inspector, "pick_parent") != null, "3D parent pick button is missing")
	check(button_named(inspector, "recenter_to_parent") != null, "parent-origin button is missing")

	# Recenter a parented light to the object origin.
	inspector.set_parent(1)
	await frames(4)
	inspector = current_inspector("LightInspector")
	if inspector == null:
		return
	inspector.set_number(2.0, 0)
	inspector.set_number(3.0, 1)
	inspector.set_number(4.0, 2)
	await frames(2)
	inspector.recenter_to_parent()
	await frames(4)
	check(light.get_parent() == object_mesh, "parented light is not under the requested object")
	check(light.position.length() < 0.001, "recenter did not zero the parent-relative position")
	check(light.global_position.distance_to(object_mesh.global_position) < 0.001, "recenter did not reach the parent origin")

	# The same action uses the world origin for an unparented light.
	inspector = current_inspector("LightInspector")
	if inspector == null:
		return
	inspector.set_parent(0)
	await frames(4)
	inspector = current_inspector("LightInspector")
	if inspector == null:
		return
	inspector.set_number(2.0, 0)
	inspector.set_number(3.0, 1)
	inspector.set_number(4.0, 2)
	await frames(2)
	inspector.recenter_to_parent()
	await frames(4)
	check(light.global_position.length() < 0.001, "unparented recenter did not reach the world origin")

	# Pick the object in 3D and preserve the light's global transform.
	inspect_light_at(0)
	await frames(3)
	inspector = current_inspector("LightInspector")
	if inspector == null:
		return
	var before = light.global_transform
	inspector.pick_parent()
	await frames(2)
	check(editor.parent_pick_active(), "3D parent pick did not enter pipette mode")
	var rig = first_of_class(editor, "CameraRigOrbit")
	var camera = first_of_class(editor, "Camera3D")
	check(rig != null and camera != null, "parent-tools camera is missing")
	if rig == null or camera == null:
		return
	rig.set_process(false)
	var origin = object_mesh.global_position
	var pick_point = origin + Vector3(-0.25, 0.25, 0.0)
	camera.global_position = pick_point + Vector3(0.0, 0.0, 10.0)
	camera.look_at(pick_point, Vector3.UP)
	await frames(3)
	await physics_frame
	var screen = camera.unproject_position(pick_point)
	rig.emit_signal("viewport_clicked", screen)
	await frames(4)
	check(not editor.parent_pick_active(), "parent pick did not finish after an object click")
	check(light.get_parent() == object_mesh, "3D parent pick did not assign the clicked object")
	check(light.global_position.distance_to(before.origin) < 0.01, "3D parent pick changed the global position")

	# Escape cancels a later pick without changing the existing parent.
	inspector = current_inspector("LightInspector")
	if inspector != null:
		inspector.pick_parent()
		await frames(2)
		check(editor.parent_pick_active(), "second parent pick did not start")
		var escape = InputEventKey.new()
		escape.keycode = KEY_ESCAPE
		escape.physical_keycode = KEY_ESCAPE
		escape.pressed = true
		Input.parse_input_event(escape)
		await frames(2)
		var release = InputEventKey.new()
		release.keycode = KEY_ESCAPE
		release.physical_keycode = KEY_ESCAPE
		release.pressed = false
		Input.parse_input_event(release)
		await frames(2)
		check(not editor.parent_pick_active(), "Escape did not cancel parent pick")
		check(light.get_parent() == object_mesh, "Escape changed the existing parent")

func test_wave_killer_layer() -> void:
	editor.on_open_file_selected(ProjectSettings.globalize_path(WAVE_KILLER_FIXTURE))
	await frames(6)
	var objects: Array = []
	collect_class(editor, "Sr2Object", objects)
	check(objects.size() == 1, "wave-killer fixture object count changed")
	var rig = first_of_class(editor, "CameraRigOrbit")
	var camera = first_of_class(editor, "Camera3D")
	var panel = first_of_class(editor, "ViewportVisibilityPanel")
	var wave_toggle = null
	if panel != null:
		wave_toggle = panel.find_child("wave_killer", true, false) as CheckBox
	check(rig != null and camera != null, "wave-killer fixture camera is missing")
	check(wave_toggle != null, "wave-killer visibility toggle is missing")
	if wave_toggle != null:
		check(not wave_toggle.button_pressed, "wave killers are not hidden by default")
	if objects.is_empty() or rig == null or camera == null:
		await open_fixture()
		return

	var object_mesh = objects[0].get_node_or_null("mesh") as Node3D
	check(object_mesh != null, "wave-killer object mesh is missing")
	if object_mesh != null:
		var primary = object_mesh.get_node_or_null("submeshinst_a") as MeshInstance3D
		var shadow = object_mesh.get_node_or_null("submeshinst_b") as MeshInstance3D
		check(primary != null and primary.get_layer_mask() == WAVE_KILLER_LAYER, "wave-killer primary geometry is on the wrong layer")
		if shadow != null:
			check(shadow.get_layer_mask() == WAVE_KILLER_LAYER, "wave-killer shadow geometry is on the wrong layer")

	var old_cull_mask = camera.cull_mask
	var old_processing = rig.is_processing()
	rig.set_process(false)
	var pick_point = Vector3.ZERO
	if object_mesh != null:
		pick_point = object_mesh.global_position + Vector3(-0.25, 0.25, 0.0)
	camera.global_position = pick_point + Vector3(0.0, 0.0, 10.0)
	camera.look_at(pick_point, Vector3.UP)
	camera.cull_mask = 0
	await frames(3)
	await physics_frame
	await frames(2)
	editor.deselect()
	var object_button = browser_button("ObjectBrowser", 0)
	check(object_button != null, "wave-killer object browser row is missing")
	var screen = camera.unproject_position(pick_point)
	rig.emit_signal("viewport_clicked", screen)
	await frames(4)
	check(object_button != null and not object_button.button_pressed, "hidden wave killer was picked")

	camera.cull_mask = WAVE_KILLER_LAYER
	if wave_toggle != null:
		wave_toggle.button_pressed = true
		wave_toggle.emit_signal("toggled", true)
	await frames(3)
	check((camera.cull_mask & WAVE_KILLER_LAYER) != 0, "wave-killer toggle did not enable its layer")
	editor.deselect()
	screen = camera.unproject_position(pick_point)
	rig.emit_signal("viewport_clicked", screen)
	await physics_frame
	await frames(4)
	object_button = browser_button("ObjectBrowser", 0)
	check(object_button != null and object_button.button_pressed, "visible wave killer was not picked")

	camera.cull_mask = old_cull_mask
	rig.set_process(old_processing)
	await open_fixture()

func run() -> void:
	root.size = Vector2i(1280, 720)
	await frames(2)
	editor = (load("res://scenes/chonker_scene.tscn") as PackedScene).instantiate()
	root.add_child(editor)
	await frames(3)
	await open_fixture()
	await test_wave_killer_layer()
	await test_picking_fallback()
	await test_selection_and_inspector()
	await test_gizmo_cancel_on_inspector_edit()
	await test_parent_tools()
	await finish()
