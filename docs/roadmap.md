# Roadmap

Open work on Kition Motion, in order, from the feature catalogue (`features.yaml`). Each item names
where its detail lives.

1. **Prove the P0 features end to end:** `motion.agent.places`, `motion.agent.premises`, `motion.model.objects`: each needs a case that shows it working in the editor and surviving save and reopen before it is `has`. Detail in [gaps.md](gaps.md).
2. **Then the P1 features:** `motion.collab.drafts`, `motion.file.projects`, `motion.render.queue`, `motion.edit.history`, `motion.comp.settings`, `motion.layer.styles`, `motion.layer.masks`, `motion.layer.create`, `motion.view.3d`, `motion.camera.lights`, `motion.text.animate`, `motion.keys.properties`, `motion.project.items`, `motion.markers.manage`, `motion.shape.paths`, `motion.effect.apply`, `motion.time.navigate`, `motion.track.motion`, `motion.paint.distort`, `motion.graphics.templates`. Detail in [gaps.md](gaps.md).
3. **Then the P2 features:** `motion.ai.models`, `motion.app.scripting`, `motion.app.workspace`. Detail in [gaps.md](gaps.md).
4. **Keep the catalogue complete:** every new engine command joins a feature in `features.yaml` with a case.
