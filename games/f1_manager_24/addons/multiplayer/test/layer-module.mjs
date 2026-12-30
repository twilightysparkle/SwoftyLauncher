// The game's own layers for a test: a page's document over `layers`, and one layer with what is drawn in it.
export function layer(priority, ...shows) {
    return { getAttribute: () => String(priority), getElementsByClassName: (name) => (shows.includes(name) ? [{}] : []) };
}

// The layer the game's sim speed sign leaves behind: no priority, its class and nothing to see.
export function speedSign() {
    return { className: "Layer_root SimSpeedDisplay_root", classList: { contains: (name) => name === "SimSpeedDisplay_root" }, getAttribute: () => null, getElementsByClassName: () => [], children: [] };
}

export function layered(layers) {
    return { getElementsByClassName: (name) => (name === "LayerCollection" ? [{ children: layers }] : []) };
}
