// The design-system fixture's shared components: a button and a card, styled by tokens.css.
customElements.define("ps-button", class extends HTMLElement {
  connectedCallback() {
    this.setAttribute("role", "button");
  }
});

customElements.define("ps-card", class extends HTMLElement {});
