// SPDX-License-Identifier: GPL-3.0-or-later
// The block editor of reports: Blockly set up so that it works under the staff security
// policy as it is (docs/specs/operations/reports.md, "Block editor", items 1 to 4).
// Blockly by itself adds its rules to the page in <style> elements, draws the arrow of a
// list from a data: address, and gives the text of a warning a style attribute; the policy
// refuses all three. Here the rules come from /static/blockly/blockly.css, the arrow from a
// file, and the direction of the text from script. Firefox also refuses the SVG animation
// the library draws where two blocks join, so here blocks join without it.
(() => {
  "use strict";
  const { Blockly } = window;
  if (!Blockly) return;
  const media = "/static/blockly/";
  // The style sheet is written for this name of renderer and of theme.
  const name = "elzevir";

  class Constants extends Blockly.zelos.ConstantProvider {
    constructor() {
      super();
      this.FIELD_DROPDOWN_SVG_ARROW_DATAURI = `${media}dropdown-arrow.svg`;
    }

    // Blockly adds the renderer's <style> here; blockly.css already has those rules.
    injectCSS_() {}
  }

  class Renderer extends Blockly.zelos.Renderer {
    makeConstants_() {
      return new Constants();
    }
  }

  // The library's own method, but for the direction, which it writes as an attribute.
  Blockly.bubbles.TextBubble.prototype.createParagraph = function createParagraph(container) {
    const { dom, Svg } = Blockly.utils;
    const paragraph = dom.createSvgElement(
      Svg.G,
      {
        class: "blocklyText blocklyBubbleText blocklyNoPointerEvents",
        transform: `translate(0,${Blockly.bubbles.Bubble.BORDER_WIDTH})`,
      },
      container,
    );
    paragraph.style.direction = this.workspace.RTL ? "rtl" : "ltr";
    return paragraph;
  };

  // The library's own method, but for the ring it animates around the join.
  Blockly.dragging.BlockDragStrategy.prototype.applyConnections = function applyConnections({ local, neighbour }) {
    local.connect(neighbour);
    const root = this.block.getRootBlock();
    Blockly.renderManagement.finishQueuedRenders().then(() => setTimeout(() => root.bringToFront()));
  };

  Blockly.blockRendering.register(name, Renderer);
  const theme = Blockly.Theme.defineTheme(name, { name, base: Blockly.Themes.Classic });

  window.ElzevirReportBlocks = {
    /** Puts the editor in `container`, with the blocks offered by `toolbox`. `more` are the
     * options of the library that depend on the blocks. */
    inject(container, toolbox, more = {}) {
      return Blockly.inject(container, {
        ...more,
        toolbox,
        media,
        theme,
        renderer: name,
        css: false,
        sounds: false,
        comments: false,
        // Undo brings a deleted block back.
        trashcan: false,
      });
    },
  };
})();
