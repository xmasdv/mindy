// The recipients a reply offered to add, when there are several: the list dialog shows them (null when closed).
import type { Address } from "../types";

class AddOffer {
  list = $state<Address[] | null>(null);

  open(list: Address[]): void {
    this.list = list;
  }

  close(): void {
    this.list = null;
  }
}

export const addOffer = new AddOffer();
