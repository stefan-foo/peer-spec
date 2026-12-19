/** The portion of Nayuki's v1.8.0 encoder used by Peer Spec. */
export const qrcodegen: {
  readonly QrCode: {
    readonly Ecc: { readonly MEDIUM: { readonly ordinal: number; readonly formatBits: number } };
    encodeText(
      text: string,
      level: { readonly ordinal: number; readonly formatBits: number },
    ): { readonly size: number; getModule(x: number, y: number): boolean };
  };
};
