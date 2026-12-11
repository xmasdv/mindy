<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import Composer from "./Composer.svelte";

  /** The reader's toolbar slot, where the reply's command bar takes the place of the message actions. */
  let { cmdTarget = null }: { cmdTarget?: HTMLElement | null } = $props();
</script>

<!-- The reply, reply-all or forward being written, shown inside the reader below the message header. -->
{#if mail.compose && mail.composeInline}
  {#key mail.compose}
    <Composer draft={mail.compose} inline {cmdTarget} />
  {/key}
{/if}
