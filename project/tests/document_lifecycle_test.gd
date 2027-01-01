extends SceneTree

const FIXTURE = "res://tests/fixtures/synthetic_chunk.g_chunk_pc"
const OUTPUT_DIR = "user://phase3_document_lifecycle"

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

func chunk_count() -> int:
	var chunks: Array = []
	collect_class(editor, "Chunk", chunks)
	return chunks.size()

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

func text_edit(inspector: Node, node_name: String) -> LineEdit:
	var edits: Array = []
	collect_class(inspector, "LineEdit", edits)
	for edit in edits:
		if edit.name == node_name:
			return edit
	return null

func current_light_name() -> String:
	var inspector = current_inspector()
	if inspector == null:
		return ""
	var edit = text_edit(inspector, "set_light_name")
	return edit.text if edit != null else ""

func edit_name(value: String) -> void:
	var inspector = await reopen(0)
	if inspector == null:
		check(false, "inspector missing while editing " + value)
		return
	inspector.set_light_name(value)
	await frames(2)

func unsaved_visible() -> bool:
	var dialog = editor.get_node_or_null("unsaved_changes_dialog")
	return dialog != null and dialog.visible

func output_path(name: String) -> String:
	return ProjectSettings.globalize_path(OUTPUT_DIR + "/" + name)

func read_bytes(path: String) -> PackedByteArray:
	var file = FileAccess.open(path, FileAccess.READ)
	if file == null:
		return PackedByteArray()
	var bytes = file.get_buffer(file.get_length())
	file.close()
	return bytes

func remove_output(name: String) -> void:
	var path = output_path(name)
	if FileAccess.file_exists(path):
		DirAccess.remove_absolute(path)

func finish() -> void:
	print("DOCUMENT_SMOKE failures=", failures.size())
	editor.queue_free()
	await frames(2)
	quit(0 if failures.is_empty() else 1)

func run() -> void:
	root.size = Vector2i(1280, 720)
	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(OUTPUT_DIR))
	for name in [
		"first.chunk_pc", "first.g_chunk_pc", "first.peg_pc", "first.g_peg_pc",
		"second.chunk_pc", "second.g_chunk_pc", "second.peg_pc", "second.g_peg_pc",
		"third.chunk_pc", "third.g_chunk_pc", "third.peg_pc", "third.g_peg_pc",
		"invalid.txt",
	]:
		remove_output(name)
	await frames(2)
	editor = (load("res://scenes/chonker_scene.tscn") as PackedScene).instantiate()
	root.add_child(editor)
	await frames(3)
	var fixture_path = ProjectSettings.globalize_path(FIXTURE)
	editor.on_open_file_selected(fixture_path)
	await frames(6)
	check(chunk_count() == 1, "fixture did not open")
	check(not editor.is_dirty(), "new document starts dirty")

	var inspector = await reopen(0)
	check(inspector != null, "initial inspector is missing")
	if inspector == null:
		await finish()
		return
	var original_name = text_edit(inspector, "set_light_name").text

	await edit_name("dirty-open")
	editor.on_open_file_selected(fixture_path)
	await frames(2)
	check(editor.is_dirty(), "Open guard cleared dirty state")
	check(chunk_count() == 1, "Open guard replaced the document")
	check(unsaved_visible(), "Open guard did not show the unsaved dialog")
	editor.on_unsaved_cancel()
	await frames(2)
	check(editor.is_dirty(), "Cancel discarded unsaved changes")

	editor.on_files_dropped(PackedStringArray([fixture_path]))
	await frames(2)
	check(unsaved_visible(), "file drop did not request unsaved confirmation")
	editor.get_node("unsaved_changes_dialog").emit_signal("custom_action", "discard")
	await frames(6)
	check(not editor.is_dirty(), "discarding Open did not reload a clean document")
	inspector = await reopen(0)
	check(current_light_name() == original_name, "discarding Open retained edited data")

	await edit_name("dirty-reload")
	editor.request_reload()
	await frames(2)
	check(unsaved_visible(), "reload did not request unsaved confirmation")
	editor.on_unsaved_discard()
	await frames(6)
	check(not editor.is_dirty(), "Discard changes and reload stayed dirty")
	inspector = await reopen(0)
	check(current_light_name() == original_name, "reload retained edited data")

	await edit_name("dirty-close")
	editor.request_close()
	await frames(2)
	check(unsaved_visible(), "Close did not request unsaved confirmation")
	editor.on_unsaved_cancel()
	await frames(2)
	check(chunk_count() == 1, "Cancel closed the document")
	editor.request_close()
	editor.on_unsaved_discard()
	await frames(6)
	check(chunk_count() == 0, "Discard did not close the document")

	editor.on_open_file_selected(fixture_path)
	await frames(6)
	await edit_name("dirty-quit")
	editor.request_quit()
	await frames(2)
	check(unsaved_visible(), "Quit did not request unsaved confirmation")
	editor.on_unsaved_cancel()
	await frames(2)
	check(chunk_count() == 1, "Cancel quit the document")

	editor.on_save_file_selected(output_path("invalid.txt"))
	await frames(2)
	check(editor.is_dirty(), "failed Save As cleared dirty state")
	check(chunk_count() == 1, "failed Save As replaced the document")

	editor.on_save_file_selected(output_path("first.chunk_pc"))
	await frames(6)
	check(not editor.is_dirty(), "Save As did not clear dirty state")
	check(FileAccess.file_exists(output_path("first.chunk_pc")), "first Save As chunk is missing")
	check(FileAccess.file_exists(output_path("first.g_chunk_pc")), "first Save As GPU companion is missing")

	var expected_gpu := PackedByteArray()
	var first_gpu_path = output_path("first.g_chunk_pc")
	var gpu_file = FileAccess.open(first_gpu_path, FileAccess.READ_WRITE)
	check(gpu_file != null, "could not open first GPU companion")
	if gpu_file != null:
		gpu_file.seek_end()
		gpu_file.store_8(0x7f)
		gpu_file.close()
		expected_gpu = read_bytes(first_gpu_path)

	await edit_name("second-edit")
	editor.on_save_file_selected(output_path("second.chunk_pc"))
	await frames(6)
	check(not editor.is_dirty(), "chained Save As did not clear dirty state")
	check(read_bytes(output_path("second.g_chunk_pc")) == expected_gpu, "chained Save As used the original companion source")

	await edit_name("close-save")
	editor.request_close()
	await frames(2)
	editor.get_node("unsaved_changes_dialog").emit_signal("confirmed")
	await frames(2)
	editor.on_save_file_selected(output_path("invalid.txt"))
	await frames(2)
	check(editor.is_dirty(), "failed guarded Save As cleared dirty state")
	check(chunk_count() == 1, "failed guarded Save As discarded the document")
	editor.on_save_file_selected(output_path("third.chunk_pc"))
	await frames(6)
	check(FileAccess.file_exists(output_path("third.chunk_pc")), "Save As before Close did not save")
	check(chunk_count() == 0, "Save As before Close did not resume Close")

	await finish()
