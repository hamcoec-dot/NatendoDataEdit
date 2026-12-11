<script lang="ts">
  // "Which cells" in Export, Split, the database, encrypted and share-safe copies (see lib/hiddenCells).
  import { backend, errorText } from "./backend";
  import { ALL_ROWS, whichCells, type CellsChoice, type CellsView, type Which } from "./hiddenCells";

  interface Props {
    doc: number;
    header: boolean;
    view: CellsView;
    choice: CellsChoice;
  }
  let { doc, header, view, choice = $bindable() }: Props = $props();

  let which = $state<Which>("default");
  let problem = $state("");
  let asked = 0;

  $effect(() => {
    const w = which;
    const h = header;
    const v = view;
    const me = ++asked;
    problem = "";
    if (w !== "hidden") {
      choice = whichCells(w, v, h, 0);
      return;
    }
    // Not ready until the hidden rows are counted: never the choice before.
    choice = { ready: false, cells: null, rows: v.rows, said: "" };
    backend()
      .hiddenRowsIn(doc, ALL_ROWS, h)
      .then((n) => {
        if (me === asked) choice = whichCells(w, v, h, n);
      })
      .catch((e: unknown) => {
        if (me === asked) problem = errorText(e);
      });
  });
</script>

<label class="row">Which cells
  <select bind:value={which} data-testid="which-cells">
    <option value="default">Shown rows, all columns</option>
    <option value="shown">Shown cells only</option>
    <option value="hidden">Hidden cells only</option>
  </select>
</label>
{#if problem || choice.said}<p class="note" data-testid="which-said">{problem || choice.said}</p>{/if}
