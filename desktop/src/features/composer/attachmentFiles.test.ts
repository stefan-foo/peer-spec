import { describe, expect, it } from "vitest";

import { addRefusal, holdingsOf, kindOf, limitRefusal, pastedName } from "./attachmentFiles";

describe("pastedName", () => {
  it("names a pasted screenshot image.png, image-1.png and so on, past the names already used", () => {
    const shot = { name: "image.png", type: "image/png" };
    expect(pastedName(shot, new Set())).toBe("image.png");
    expect(pastedName(shot, new Set(["image.png"]))).toBe("image-1.png");
    expect(pastedName({ name: "", type: "image/jpeg" }, new Set(["image.jpg", "image-1.jpg"]))).toBe(
      "image-2.jpg",
    );
  });

  it("keeps the name of a pasted file that has one", () => {
    expect(pastedName({ name: "login-error.png", type: "image/png" }, new Set())).toBe("login-error.png");
    expect(pastedName({ name: "notes.pdf", type: "application/pdf" }, new Set())).toBe("notes.pdf");
  });
});

describe("kindOf", () => {
  it("takes a picture by its type, or by its extension when the system names none", () => {
    expect(kindOf({ name: "a.bin", type: "image/webp" })).toBe("image");
    expect(kindOf({ name: "a.PNG", type: "" })).toBe("image");
    expect(kindOf({ name: "a.pdf", type: "application/pdf" })).toBe("file");
  });
});

describe("limitRefusal", () => {
  const mb = 1024 * 1024;
  it("refuses what the core refuses, naming the limit", () => {
    expect(limitRefusal({ count: 0, bytes: 0 }, "image", 3.75 * mb)).toBeNull();
    expect(limitRefusal({ count: 0, bytes: 0 }, "image", 3.75 * mb + 1)).toMatch(
      /image can be at most 3.75 MB/,
    );
    expect(limitRefusal({ count: 0, bytes: 0 }, "file", 20 * mb + 1)).toMatch(/file can be at most 20 MB/);
    expect(limitRefusal({ count: 10, bytes: 0 }, "file", 1)).toMatch(/at most 10 attachments/);
    expect(limitRefusal(holdingsOf([{ bytes: 20 * mb }]), "file", 13 * mb)).toMatch(/at most 32 MB together/);
    expect(limitRefusal({ count: 0, bytes: 0 }, "file", 0)).toBe("it is empty");
  });
});

describe("addRefusal", () => {
  const mb = 1024 * 1024;
  it("leaves the size of a big image to the core, which sees it after it was shrunk", () => {
    expect(addRefusal({ count: 0, bytes: 0 }, "image", 30 * mb)).toBeNull();
    expect(addRefusal({ count: 0, bytes: 0 }, "file", 30 * mb)).toMatch(/file can be at most 20 MB/);
    expect(addRefusal({ count: 0, bytes: 0 }, "image", 0)).toBe("it is empty");
    expect(addRefusal({ count: 10, bytes: 0 }, "image", 1)).toMatch(/at most 10 attachments/);
  });
});
