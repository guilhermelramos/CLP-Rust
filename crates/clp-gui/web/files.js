export function pick(extension) {
    return new Promise((resolve, reject) => {
        const input = document.createElement("input");
        input.type = "file";
        input.accept = extension
            .split(",")
            .map((ext) => "." + ext.trim())
            .join(",");
        input.oncancel = () => resolve(null);
        input.onchange = async () => {
            const file = input.files[0];
            if (!file) return resolve(null);
            if (file.size > 16 * 1024 * 1024) return reject();
            try {
                resolve(new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer()));
            } catch (error) {
                reject(error);
            }
        };
        input.click();
    });
}

export function download(name, bytes) {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60000);
}
