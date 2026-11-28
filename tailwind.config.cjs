module.exports = {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        primary: "var(--accent)",
        "primary-foreground": "white",
        card: "var(--panel)",
        "card-foreground": "var(--ink)",
        background: "var(--panel)",
        border: "var(--line)",
        input: "var(--line)",
        ring: "var(--accent)",
        accent: "var(--tint)",
        "accent-foreground": "var(--ink)",
        "muted-foreground": "var(--muted)",
      },
    },
  },
};
