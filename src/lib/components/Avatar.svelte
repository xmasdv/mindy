<script lang="ts">
  import { initialsOf } from "#lib/contacts/rank";
  import { avatarHue } from "#lib/reader-avatar";
  import { contacts } from "#lib/stores/contacts.svelte";
  import type { Contact } from "#lib/ipc-types.generated";

  // A person's picture: the stored photo when the book has one, else initials on a colour from the address.
  // `size` is the diameter in px; the initials scale with it.
  interface Props {
    name: string;
    email: string;
    size?: number;
    /** The book's contact for this person, when there is one (its photo is loaded on demand). */
    contact?: Contact | null;
  }
  let { name, email, size = 34, contact = null }: Props = $props();

  let photo = $state<string | null>(null);

  $effect(() => {
    const id = contact?.hasPhoto ? contact.id : null;
    photo = null;
    if (!id) return;
    let live = true;
    void contacts.photoFor(id).then((found) => {
      if (live) photo = found;
    });
    return () => {
      live = false;
    };
  });

  const hue = $derived(avatarHue({ name: name || null, email }));
</script>

<span class="avatar" style:width="{size}px" style:height="{size}px" style:font-size="{Math.round(size * 0.38)}px" style:background="hsl({hue} 45% 42%)" aria-hidden="true">
  {#if photo}<img src={photo} alt="" />{:else}{initialsOf(name, email)}{/if}
</span>

<style>
  .avatar {
    flex: none;
    display: grid;
    place-items: center;
    overflow: hidden;
    border-radius: 50%;
    color: var(--avatar-text);
    font-weight: 600;
    line-height: 1;
    user-select: none;
  }
  .avatar img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
