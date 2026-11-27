// Load this expression in functions.exec and pass its tools object.
// The adapter only reads Google Sheets and stores native JSON in the local workspace.
(async ({ tools, workspace, linkId, brand, model, snapshotDir }) => {
    if (!/^\.local\/[a-zA-Z0-9_-]+(?:\/[a-zA-Z0-9_-]+)*$/.test(snapshotDir)) {
        throw Error("Use an unused directory below .local");
    }
    const spreadsheetId = "1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c";
    const connection = { spreadsheet_id: spreadsheetId, link_id: linkId };
    const content = result => {
        if (result.isError || result.structuredContent?.spreadsheetId !== spreadsheetId) {
            throw Error("The HallJoy Sheet read failed: " + JSON.stringify(result.content).slice(0, 600));
        }
        return result.structuredContent;
    };
    const metadata = content(await tools.mcp__codex_apps__google_drive_get_spreadsheet_metadata(connection));
    const main = metadata.sheets.find(s => s.properties.title === "Main" && s.properties.sheetId === 0);
    const count = main?.properties.gridProperties.rowCount;
    if (!Number.isInteger(count) || count < 2) throw Error("Cannot establish Main grid bounds");

    const read = async (ranges, cell_fields) => content(
        await tools.mcp__codex_apps__google_drive_get_spreadsheet_cells({ ...connection, ranges, cell_fields })
    );
    const ranges = [];
    for (let start = 1; start <= count; start += 450) {
        ranges.push("Main!A" + start + ":C" + Math.min(start + 449, count));
    }
    const bulk = await read(ranges, "formattedValue,effectiveFormat(backgroundColor,backgroundColorStyle)");
    const grids = bulk.sheets.find(s => s.properties.sheetId === 0).data;
    const targets = [];
    for (const grid of grids) {
        for (const [offset, row] of (grid.rowData ?? []).entries()) {
            if (row.values?.[0]?.formattedValue === brand && row.values?.[1]?.formattedValue === model) {
                targets.push((grid.startRow ?? 0) + offset + 1);
            }
        }
    }
    if (targets.length !== 1) throw Error("Expected one exact brand/model in Main, got " + targets.length);
    const row = targets[0];
    const detail = await read(["Main!A" + (row - 1) + ":C" + Math.min(row + 1, count)],
        "formattedValue,userEnteredValue,dataValidation,userEnteredFormat,effectiveFormat");

    const shell = async cmd => {
        const result = await tools.exec_command({ cmd, workdir: workspace, max_output_tokens: 500 });
        if (result.exit_code !== 0) throw Error(result.output);
        return result.output.trim();
    };
    await shell("New-Item -ItemType Directory -ErrorAction Stop -Path '" + snapshotDir + "' | Out-Null");
    // Windows commands have a limited length. Copy short JSON fragments locally,
    // then let Python join them. The full API response never enters model output.
    for (const [type, native] of [["main", bulk], ["detail", detail]]) {
        const json = JSON.stringify(native);
        const points = Array.from(json);
        const files = [];
        for (let i = 0; i < points.length; i += 10000) {
            const filename = type + "-" + files.length + ".part";
            const fragment = points.slice(i, i + 10000).join("");
            files.push(filename);
            await shell("$p = '" + snapshotDir + "/" + filename + "'\n" +
                "if (Test-Path -LiteralPath $p) { throw 'Snapshot fragment already exists' }\n" +
                "$data = @'\n" + fragment + "\n'@\n" +
                "[IO.File]::WriteAllText((Join-Path (Get-Location) $p), $data)");
        }
        await shell("@'\nfrom pathlib import Path\nimport json\n" +
            "root = Path(" + JSON.stringify(snapshotDir) + ")\n" +
            "parts = [root / name for name in " + JSON.stringify(files) + "]\n" +
            "data = ''.join(path.read_text(encoding='utf-8') for path in parts)\n" +
            "json.loads(data)\n" +
            "with (root / '" + type + ".json').open('x', encoding='utf-8') as output: output.write(data)\n" +
            "for path in parts: path.unlink()\n'@ | python -\nexit $LASTEXITCODE");
    }
    return { row, sheet: [snapshotDir + "/main.json", snapshotDir + "/detail.json"] };
})
