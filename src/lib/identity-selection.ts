import type { Identity } from "./types";
import { userMessage } from "./errors";

export interface IdentitySelectionState {
  accountId: string;
  selectedId: string;
  identities: Identity[];
  error: string | null;
  loading: boolean;
}

/** Owns one account's visible list; late results cannot replace a newer request. */
export class IdentitySelection {
  state: IdentitySelectionState = { accountId: "", selectedId: "", identities: [], error: null, loading: false };
  private token = 0;
  constructor(private load: (id: string) => Promise<Identity[]>, private change: (state: IdentitySelectionState) => void) {}
  private publish(state: IdentitySelectionState) { this.state = state; this.change(state); }
  async switchAccount(accountId: string): Promise<void> {
    const token = ++this.token;
    this.publish({ accountId, selectedId: "", identities: [], error: null, loading: !!accountId });
    if (!accountId) return;
    try {
      const identities = await this.load(accountId);
      if (token === this.token) this.publish({ ...this.state, identities, loading: false });
    } catch (error) {
      if (token === this.token) this.publish({ ...this.state, error: userMessage(error), loading: false });
    }
  }
  select(id: string): void {
    this.publish({ ...this.state, selectedId: this.state.identities.some((i) => i.id === id) ? id : "" });
  }
}
