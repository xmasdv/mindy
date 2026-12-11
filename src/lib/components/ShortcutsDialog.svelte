<script lang="ts">
  import { shortcutsFor, type Shortcut, type ShortcutGroup, type ShortcutId } from "#lib/shortcuts";
  import { keyboard } from "#lib/keyboard.svelte";
  import { tr } from "#lib/locale.svelte";
  const labels: Record<ShortcutId, string> = {
    newMessage: "Nuevo mensaje", reply: "Responder", replyAll: "Responder a todos", forward: "Reenviar",
    search: "Buscar", send: "Enviar mensaje", closeDialog: "Cerrar mensaje, redactor o diálogo",
    toggleRead: "Marcar como leído / no leído", markRead: "Marcar como leído", markUnread: "Marcar como no leído",
    archive: "Archivar", move: "Mover a…", toggleSelect: "Seleccionar / quitar selección del mensaje", toggleStar: "Destacar / quitar destacado", delete: "Eliminar",
    refresh: "Recibir mensajes", next: "Mensaje siguiente", previous: "Mensaje anterior", open: "Abrir mensaje", help: "Atajos de teclado",
  };
  const groups: Record<ShortcutGroup, string> = { Messages: "Mensajes", Navigation: "Navegación", Composer: "Redactor", General: "General" };
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  const uid = $props.id();
  let { onclose }: { onclose: () => void } = $props();

  const GROUPS: ShortcutGroup[] = ["Messages", "Navigation", "Composer", "General"];
  const byGroup = (group: ShortcutGroup): Shortcut[] => shortcutsFor(keyboard.preset).filter((s) => s.group === group);
  const presetName = $derived(
    keyboard.preset === "outlook" ? "Outlook" : keyboard.preset === "gmail" ? "Gmail" : "Mindy",
  );
</script>

<Modal labelledby="{uid}-title" width="560px" onrequestclose={onclose}>
  <div class="dialog">
    <header>
      <h2 id="{uid}-title">{tr("Keyboard shortcuts", "Atajos de teclado")}</h2>
      <button class="icon-btn" type="button" aria-label={tr("Close", "Cerrar")} onclick={onclose}><Icon name="x" /></button>
    </header>
    <div class="body">
      <p class="preset">
        {tr(`Active preset: ${presetName}. Change it in Settings → General → Keyboard.`, `Estilo activo: ${presetName}. Cámbialo en Configuración → General → Teclado.`)}
      </p>
      {#each GROUPS as group (group)}
        <section>
          <h3>{tr(group, groups[group])}</h3>
          <dl>
            {#each byGroup(group) as s (s.id)}
              <dt>{tr(s.label, labels[s.id])}</dt>
              <dd>
                {#each s.display as keys, i (keys)}
                  {#if i > 0}<span class="or">{tr("or", "o")}</span>{/if}
                  <kbd>{keys}</kbd>
                {/each}
              </dd>
            {/each}
          </dl>
        </section>
      {/each}
      <p class="hint">{tr("Single-letter shortcuts are off while you type or while a dialog is open.", "Los atajos de una sola letra se desactivan mientras escribes o cuando hay un diálogo abierto.")}</p>
    </div>
  </div>
</Modal>

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 96px);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-3) var(--space-3) var(--space-3) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .body {
    overflow-y: auto;
    padding: var(--space-4) var(--space-5) var(--space-5);
  }
  h3 {
    margin: var(--space-3) 0 var(--space-2);
    font-size: var(--text-sm);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }
  dl {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 6px var(--space-4);
    margin: 0;
  }
  dt {
    color: var(--text-primary);
  }
  dd {
    margin: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    justify-content: flex-end;
  }
  .or {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .preset {
    margin: 0 0 var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .hint {
    margin: var(--space-4) 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
</style>
