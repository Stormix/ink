# Tables, dashboards and charts in Ink

## Pick the form

Write down the question the reader has. It decides the form.

| Question | Form |
| --- | --- |
| How much is it now? | One number, with its unit and what it is compared with |
| Which one is higher? | Sorted bars on one scale, or a table column with small bars |
| How does it change? | A line, with the time axis to scale |
| What is it made of? | One divided bar. A ring only for two to four parts |
| What are the exact values, and can I act on them? | A table |
| What needs me? | A short list in order of urgency, each with its action |

A dashboard answers one main question first. Give that answer the largest area. A row of equal number cards says that nothing matters more than the rest, so use one only when that is true.

## Real numbers

- Generate the rows once in the program and compute totals, shares and chart heights from them. Then nothing disagrees.
- Show enough rows to look used, with a long name, a zero and an unusual value among them.
- Give a chart the unit, the period and the source where the reader needs them. Mark invented figures as sample data when you report back.
- Start bars at zero. If a line chart does not, show the axis values.

## Tables

- A table is a column of rows, and each row is a row frame. Every row uses the same column widths: `fixed` for numbers, dates and status, `fill` for the one column with names.
- Align text left and numbers right, with the headers aligned like their columns. Keep the same number of decimals in a column.
- Rows of 40 to 48 suit most tables, and 32 to 40 suit a tool people use all day. Separate them with space or one thin line, not with both and a box.
- Show the state of the table: the sorted column, a selected row, active filters, and how many rows there are.
- On a phone, use a list. See `screens.md`.

```js
const boats = [["Saltholm North", 412, 0.94], ["Little Heron Island", 96, 0.31], ["Quarry Pier", 0, 0]];
const columns = [["Route", null], ["Passengers", 120], ["Full", 72]];
const cell = (i, text, more) => ({
  kind: "text", name: columns[i][0], text, font_size: 14, fill: "#14213D",
  ...(columns[i][1] ? { width: columns[i][1], width_mode: "fixed", typography: { align: "right" } } : { width_mode: "fill" }),
  ...more,
});
const line = (name, cells) => ({
  kind: "frame", name, width_mode: "fill", height: 44,
  layout: { direction: "row", gap: 16, padding: [0, 16, 0, 16], align: "center" }, children: cells,
});
const spot = Call("find_space", { page_id: ink.page, width: 560, height: 200 }).bounds;
const table = Insert(ink.page, {
  kind: "frame", name: "Boats today", x: spot.x, y: spot.y, width: 560, height_mode: "fit", fill: "#FFFFFF",
  layout: { direction: "column" },
  children: [
    line("Header", columns.map(([name], i) => cell(i, name, { font_size: 12, font_weight: 600, fill: "#52607A" }))),
    ...boats.map(([route, people, full]) => line(route, [
      cell(0, route), cell(1, people.toLocaleString("en-US")), cell(2, `${Math.round(full * 100)}%`),
    ])),
    line("Total", [cell(0, "All routes", { font_weight: 600 }), cell(1, String(boats.reduce((sum, b) => sum + b[1], 0)), { font_weight: 600 }), cell(2, "")]),
  ],
});
return { table, issues: Check(table) };
```

## Charts

For a plain chart, run `execute` with `preset: "bar-chart"`, `"line-chart"` or `"donut-chart"` instead of `source`, and `inputs` such as `{ "values": "Mon 12, Tue 18, Wed 9", "color": "#0F766E" }`. `at` sets the place. The layers stay editable.

When the chart is the main thing on the screen, draw it yourself so that it belongs to the design:

- Compute every position from the data in one free frame. Put axis, marks and labels in that frame, so they share a scale.
- Use the accent for the value that answers the question, and a quiet color for the rest.
- Label the marks directly when there is room, and leave out the legend. Drop axis labels that would touch.
- Draw a line or an area as one path. `ink:ink-scripts` covers paths and larger scripts.

## Check

- Add up one column and compare it with the total on the screen.
- Compare two bars with their values. Is the ratio right?
- Look at the design at half size. Can you still tell the answer to the main question?
- Do counts, filters and selected rows agree with each other?
