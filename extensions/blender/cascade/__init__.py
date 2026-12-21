"""Ask Cascade from Blender's sidebar; the answer lands in a text block named "Cascade"."""

import json
import threading
import urllib.error
import urllib.request

import bpy

bl_info = {
    "name": "Cascade",
    "author": "washedbucket",
    "version": (0, 1, 0),
    "blender": (3, 6, 0),
    "location": "3D View > Sidebar > Cascade",
    "description": "Ask the models Cascade runs on this computer",
    "category": "Development",
}

def ask(port, key, model, prompt):
    body = json.dumps({"model": model, "messages": [{"role": "user", "content": prompt}]}).encode()
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}/v1/chat/completions",
        data=body,
        headers={"authorization": f"Bearer {key}", "content-type": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=600) as response:
            return json.load(response)["choices"][0]["message"]["content"] or ""
    except urllib.error.HTTPError as error:
        raise RuntimeError(json.load(error)["error"]["message"]) from error

class CascadePreferences(bpy.types.AddonPreferences):
    bl_idname = __package__ or __name__

    key: bpy.props.StringProperty(name="API key", subtype="PASSWORD")
    port: bpy.props.IntProperty(name="Port", default=8686, min=1024, max=65535)
    model: bpy.props.StringProperty(name="Model", default="default")

    def draw(self, context):
        for name in ("key", "port", "model"):
            self.layout.prop(self, name)

class CASCADE_OT_ask(bpy.types.Operator):
    bl_idname = "cascade.ask"
    bl_label = "Ask Cascade"

    def execute(self, context):
        preferences = context.preferences.addons[__package__ or __name__].preferences
        prompt = context.window_manager.cascade_prompt.strip()
        if not prompt or not preferences.key:
            self.report({"ERROR"}, "Type a question and set the API key in the add-on's preferences")
            return {"CANCELLED"}
        # The request runs on a thread so Blender stays usable; only the timer, on the main thread, touches bpy data.
        result = []
        arguments = (preferences.port, preferences.key, preferences.model, prompt)

        def request():
            try:
                result.append(ask(*arguments))
            # shown to the user in the text block
            except Exception as error:
                result.append(f"Cascade could not answer: {error}")

        def deliver():
            if not result:
                return 0.5
            text = bpy.data.texts.get("Cascade") or bpy.data.texts.new("Cascade")
            text.write(f"> {arguments[3]}\n\n{result[0]}\n\n")
            return None

        threading.Thread(target=request, daemon=True).start()
        bpy.app.timers.register(deliver)
        self.report({"INFO"}, "Asked; the answer will appear in the Cascade text block")
        return {"FINISHED"}

class CASCADE_PT_panel(bpy.types.Panel):
    bl_label = "Cascade"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Cascade"

    def draw(self, context):
        self.layout.prop(context.window_manager, "cascade_prompt", text="")
        self.layout.operator(CASCADE_OT_ask.bl_idname)

CLASSES = (CascadePreferences, CASCADE_OT_ask, CASCADE_PT_panel)

def register():
    for item in CLASSES:
        bpy.utils.register_class(item)
    bpy.types.WindowManager.cascade_prompt = bpy.props.StringProperty(name="Question")

def unregister():
    del bpy.types.WindowManager.cascade_prompt
    for item in reversed(CLASSES):
        bpy.utils.unregister_class(item)
