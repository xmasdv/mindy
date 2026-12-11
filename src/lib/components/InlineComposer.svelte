<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import Composer from "./Composer.svelte";
</script>

<!-- The reply, reply-all or forward being written, shown inside the reader below the message header. -->
{#if mail.compose && mail.composeInline}
  {#key mail.compose}
    <Composer draft={mail.compose} inline />
  {/key}
{/if}
