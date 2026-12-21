// SPDX-License-Identifier: GPL-3.0-or-later
// Use a disposable institution, an English UI, and a fresh inventory studio account.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { join } from "node:path";
import { readFile } from "node:fs/promises";

const base = process.env.ELZEVIR_URL;
const password = process.env.ELZEVIR_PASSWORD;
assert.ok(base && password);
const browser = await chromium.launch({executablePath: process.env.CHROMIUM_PATH});
try {
  const context = await browser.newContext({ viewport: {width:1366, height:768} });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  const shot = async name => {
    if (process.env.ELZEVIR_EVIDENCE) await page.screenshot({path:join(process.env.ELZEVIR_EVIDENCE, name + ".png")});
  };
  await page.goto(base + "/equipe/login");
  await page.fill("#login", process.env.ELZEVIR_LOGIN || "reporter");
  await page.fill("#password", password);
  await page.click("form.login button[type=submit]");
  await page.waitForURL(base + "/equipe");
  await page.goto(base + "/equipe/relatorios");
  await page.getByRole("link", {name:"Report Studio"}).click();
  await page.waitForURL("**/equipe/relatorios/estudio");
  const title = process.env.ELZEVIR_REPORT_NAME || "Available inventory sample";
  const definition = page.locator('input[name="definition"]');
  const v1Fields = ["item_id", "instance_id", "home_branch_id", "holding_branch_id", "withdrawn"];
  assert.deepEqual(await page.locator("[data-field]").evaluateAll(nodes => nodes.map(el => el.dataset.field)), v1Fields);
  assert.equal(await page.locator("[data-presence]").count(), 0);
  const newReport = page.getByRole("link", {name:"New report / My reports"});
  const findColumn = page.getByRole("searchbox", {name:"Find a column", exact:true});
  const beforeColumnSearch = await definition.inputValue();
  // Cancel a real navigation, including after an export and in the inactive editor.
  async function stayInStudio() {
    const prompt = page.waitForEvent("dialog", {timeout:5000}).then(async dialog => {
      const type = dialog.type();
      await dialog.dismiss();
      assert.equal(type, "beforeunload");
    });
    await Promise.all([prompt, newReport.press("Enter")]);
  }
  const localName = page.locator('#report-editor [name="name"]');
  await localName.fill("Local draft");
  await stayInStudio();
  assert.equal(await localName.inputValue(), "Local draft");
  await localName.clear();
  const localMode = page.locator('#report-editor [name="mode"]');
  await localMode.selectOption("sql");
  const localSql = page.locator("#studio-sql");
  const initialSql = await localSql.inputValue();
  await localSql.fill("SELECT item_id FROM inventory_v1");
  await localMode.selectOption("blocks");
  await stayInStudio();
  await localMode.selectOption("sql");
  assert.equal(await localSql.inputValue(), "SELECT item_id FROM inventory_v1");
  await localSql.fill(initialSql);
  await localMode.selectOption("blocks");
  await page.locator("#column-holding_branch_id").press("Space");
  const unexpected = [];
  const accept = dialog => { unexpected.push(dialog.type()); return dialog.accept(); };
  page.on("dialog", accept);
  const localDownload = page.waitForEvent("download");
  await page.locator('button[value="csv"]').press("Enter");
  await localDownload;
  page.off("dialog", accept);
  assert.deepEqual(unexpected, []);
  await stayInStudio();
  assert.notEqual(await definition.inputValue(), beforeColumnSearch);
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await definition.inputValue(), beforeColumnSearch);
  await page.locator('#report-editor [name="value"]').fill("123");
  await page.locator('#report-editor [name="csv_bom"]').press("Space");
  page.on("dialog", accept);
  await Promise.all([page.waitForEvent("load"), newReport.press("Enter")]);
  await localName.fill("Preview draft");
  await page.locator('button[value="html"]').press("Enter");
  await page.waitForSelector("#preview-title");
  assert.equal(await localName.inputValue(), "Preview draft");
  await Promise.all([page.waitForEvent("load"), newReport.press("Enter")]);
  page.off("dialog", accept);
  assert.deepEqual(unexpected, []);
  await findColumn.fill("BRANCH hólding");
  assert.ok(await page.locator("#column-withdrawn").isHidden());
  assert.ok(await page.locator("#column-item_id").isVisible());
  const holdingRow = page.locator(".studio-column").filter({has:page.locator("#column-holding_branch_id")});
  assert.equal(await holdingRow.getByRole("button").count(), 0);
  await findColumn.press("Enter");
  assert.equal(await page.evaluate(() => document.activeElement.id), "column-holding_branch_id");
  await page.keyboard.press("Space");
  assert.equal(await holdingRow.getByRole("button").count(), 2);
  await findColumn.fill("no-such-column");
  await findColumn.press("Enter");
  assert.ok(await findColumn.evaluate(el => el === document.activeElement));
  assert.ok(await page.locator("#column-holding_branch_id").isVisible());
  await page.locator("#column-holding_branch_id").press("Space");
  assert.ok(await findColumn.evaluate(el => el === document.activeElement));
  await page.locator("#studio-undo").press("Enter");
  assert.ok(await page.locator("#column-holding_branch_id").isChecked());
  await page.locator("#studio-undo").press("Enter");
  await findColumn.press("Escape");
  assert.ok(await page.locator("#column-withdrawn").isVisible());
  assert.equal(await definition.inputValue(), beforeColumnSearch);
  // Reapplying the existing comparison must not consume the pending column redo.
  const undo = page.locator("#studio-undo");
  const redo = page.locator("#studio-redo");
  await page.locator('[data-op="equal"]').press("Enter");
  await page.locator("#socket-1").press("Enter");
  assert.equal(await definition.inputValue(), beforeColumnSearch);
  assert.ok(await undo.isDisabled());
  assert.ok(await redo.isEnabled());
  await redo.press("Enter");
  assert.ok(await page.locator("#column-holding_branch_id").isChecked());
  await undo.press("Enter");
  await page.locator("#field-1").selectOption("home_branch_id");
  assert.ok(await redo.isDisabled());
  await undo.press("Enter");
  assert.equal(await definition.inputValue(), beforeColumnSearch);
  const templates = page.getByText("Report templates", {exact:true});
  for (const [name, source, key, scope, flag, category] of [
    ["Hubs without Works", "hubs_v1", "hub_id", "full_hubs", "has_works", "Without Works"],
    ["Works without Items", "works_v1", "work_id", "full_works", "has_items", "Without Items"],
    ["Instances without Items", "instances_v1", "instance_id", "full_instances", "has_items", "Without Items"],
  ]) {
    await templates.click();
    const link = page.getByRole("link", {name, exact:true});
    await link.focus();
    await page.keyboard.press("Enter");
    const original = JSON.parse(await definition.inputValue());
    assert.deepEqual(original.filter, {equal:flag});
    await page.locator('button[value="to_sql"]').click();
    const sql = await page.locator("#studio-sql").inputValue();
    assert.ok(sql.includes("FROM " + source) && sql.endsWith("ORDER BY " + key));
    await page.locator('button[value="to_blocks"]').click();
    assert.deepEqual(JSON.parse(await definition.inputValue()), original);
    await page.locator('button[value="count"]').click();
    const count = Number(await page.getByRole("status").filter({hasText:"Matching rows:"}).locator("strong").innerText());
    assert.equal(await page.getByRole("meter", {name:category, exact:true}).getAttribute("value"), String(count));
    const download = page.waitForEvent("download");
    await page.locator('button[value="full_json"]').click();
    const data = JSON.parse(await readFile(await (await download).path(), "utf8"));
    assert.equal(data.scope, scope);
    assert.equal(data.rows.length, count);
    assert.deepEqual(data.columns, original.columns);
    assert.equal(new Set(data.rows.map(row => row[0])).size, count);
    assert.ok(data.rows.every(row => row.at(-1) === 0));
    await newReport.click();
  }
  await templates.click();
  const hubTotals = new Map();
  const workTotals = new Map();
  for (const [entity,version,keys] of [
    ["Hub",15,["hub_id","work_count","instance_count"]],
    ["Work",13,["work_id","hub_id","instance_count"]],
    ["Instance",14,["instance_id","work_id","hub_id"]],
  ]) {
    await page.getByRole("link",{name:"Holdings by "+entity,exact:true}).press("Enter");
    const original = JSON.parse(await definition.inputValue());
    assert.equal(original.version,version);
    assert.deepEqual(original.columns,[...keys,"item_count","withdrawn_count","has_items"]);
    await page.locator('button[value="to_sql"]').press("Enter");
    assert.ok((await page.locator("#studio-sql").inputValue()).includes("FROM "+entity.toLowerCase()+"_holdings_v1"));
    await page.locator('button[value="to_blocks"]').press("Enter");
    assert.deepEqual(JSON.parse(await definition.inputValue()),original);
    await page.locator('button[value="count"]').press("Enter");
    const download = page.waitForEvent("download");
    await page.locator('button[value="full_json"]').press("Enter");
    const data = JSON.parse(await readFile(await (await download).path(),"utf8"));
    assert.equal(data.scope,"full_"+entity.toLowerCase()+"_holdings");
    assert.deepEqual(data.columns,original.columns);
    assert.equal(new Set(data.rows.map(row => row[0])).size,data.rows.length);
    for (const [id,parent,third,items,withdrawn,present] of data.rows) {
      assert.ok(items >= withdrawn && withdrawn >= 0);
      assert.equal(present,Number(items > 0));
      if (entity === "Hub") {
        hubTotals.set(id,{works:parent,instances:third,items,withdrawn});
      } else if (entity === "Work") {
        if (parent !== null) {
          const hub = hubTotals.get(parent);
          hub.works--;
          hub.instances -= third;
          hub.items -= items;
          hub.withdrawn -= withdrawn;
        }
        assert.ok(third >= 0);
        if (third === 0) assert.equal(items,0);
        workTotals.set(id,{hub:parent,instances:third,items,withdrawn});
      } else {
        const work = workTotals.get(parent);
        assert.equal(third,work.hub);
        work.instances--;
        work.items -= items;
        work.withdrawn -= withdrawn;
      }
    }
    for (const [flag,name] of ["Without Items","With Items"].entries()) {
      const count = data.rows.filter(row => row[5] === flag).length;
      assert.equal(await page.getByRole("meter",{name,exact:true}).getAttribute("value"),String(count));
    }
    await page.locator('[data-op="greater"]').press("Enter");
    await page.locator("#socket-1").press("Enter");
    const field = page.getByRole("combobox",{name:"Field · Condition 1",exact:true});
    await field.selectOption("item_count");
    assert.deepEqual(JSON.parse(await definition.inputValue()).filter,{greater:"item_count"});
    await page.locator('button[value="to_sql"]').press("Enter");
    assert.ok((await page.locator("#studio-sql").inputValue()).includes("item_count > :value"));
    await newReport.click();
    await templates.click();
  }
  for (const {works,instances,items,withdrawn} of hubTotals.values()) {
    assert.deepEqual([works,instances,items,withdrawn],[0,0,0,0]);
  }
  for (const {instances,items,withdrawn} of workTotals.values()) {
    assert.deepEqual([instances,items,withdrawn],[0,0,0]);
  }
  const identifierClasses = new Map([[1,"Isbn"],[2,"Issn"],[3,"Lccn"],[4,"Ean"],[5,"Local"],[6,"Doi"],[7,"Ismn"],[8,"OclcNumber"]]);
  for (const [name,op,parent] of [
    ["Works by identifier type","has_instance_with_identifier_kind","work_id"],
    ["Instances by identifier type","has_any_identifier_kind","instance_id"],
    ["Items by identifier type","has_any_identifier_kind","instance_id"],
  ]) {
    await page.getByRole("link",{name,exact:true}).press("Enter");
    const group = page.getByRole("group",{name:"Identifier types",exact:true});
    const isbn = group.getByRole("checkbox",{name:"ISBN (1)",exact:true});
    const doi = group.getByRole("checkbox",{name:"DOI (6)",exact:true});
    const parameter = group.getByRole("checkbox",{name:/^Integer parameter/});
    await parameter.waitFor();
    const offered = await group.getByRole("checkbox").evaluateAll(boxes => boxes.map(box => box.value));
    assert.deepEqual(offered, [...identifierClasses.keys()].map(String).concat(":value"));
    assert.ok(await parameter.isChecked());
    const codes = page.getByRole("textbox",{name:/^Identifier type codes/});
    await codes.press("Tab");
    assert.ok(await isbn.evaluate(el => el === document.activeElement));
    await page.keyboard.press("Space");
    await doi.press("Space");
    await group.getByRole("checkbox",{name:"OCLC number (8)",exact:true}).press("Space");
    assert.equal(await codes.inputValue(),"1, 6, 8");
    await page.locator("#studio-undo").press("Enter");
    assert.equal(await codes.inputValue(),"1, 6");
    await page.locator("#studio-redo").press("Enter");
    await parameter.press("Space");
    const original = JSON.parse(await definition.inputValue());
    assert.deepEqual(original.filter,{[op]:"1, 6, 8, :value"});
    await page.locator('button[value="to_sql"]').press("Enter");
    assert.ok((await page.locator("#studio-sql").inputValue()).includes(op + "(" + parent + ", 1, 6, 8, :value)"));
    await page.locator('button[value="to_blocks"]').press("Enter");
    assert.deepEqual(JSON.parse(await definition.inputValue()),original);
    assert.ok(await isbn.isChecked() && await doi.isChecked() && await parameter.isChecked());
    await newReport.click();
    await templates.click();
  }
  for (const [name,source,relation] of [
    ["Works by subject","works_v1","subject"],
    ["Instances by Work subject","instances_v1","subject"],
    ["Items by Work subject","inventory_v2","subject"],
    ["Works by Agent","works_v1","agent"],
    ["Instances by Work Agent","instances_v1","agent"],
    ["Items by Work Agent","inventory_v2","agent"],
    ["Works by contribution role","works_v1","role"],
    ["Instances by contribution role","instances_v1","role"],
    ["Items by contribution role","inventory_v2","role"],
    ["Works by related Work","works_v1","related_work"],
    ["Instances by related Work","instances_v1","related_work"],
    ["Items by related Work","inventory_v2","related_work"],
    ["Works by language","works_v1","language"],
    ["Instances by Work language","instances_v1","language"],
    ["Items by Work language","inventory_v2","language"],
  ]) {
    const link = page.getByRole("link",{name,exact:true});
    const termPath = {language:"idiomas", role:"funcoes"}[relation];
    const choices = termPath
      ? page.waitForResponse(base + "/equipe/relatorios/estudio/" + termPath) : null;
    await link.focus();
    await page.keyboard.press("Enter");
    const idLabel = relation === "related_work" ? "target Work" : relation;
    const ids = page.getByRole("textbox",{name:new RegExp("Catalog " + idLabel + " IDs", "i")});
    if (name === "Works by related Work") {
      await ids.fill("123");
      await undo.press("Enter");
      assert.equal(await ids.inputValue(), ":value");
      await ids.press("End");
      await ids.press("5");
      assert.ok(await redo.isDisabled());
      await ids.press("Backspace");
      assert.ok(await ids.evaluate(el => el === document.activeElement));
      assert.ok(await undo.isDisabled());
      assert.ok(await redo.isEnabled());
      await ids.press("Tab");
      await redo.press("Enter");
      assert.equal(await ids.inputValue(), "123");
      await undo.press("Enter");
      await ids.fill("456");
      await ids.fill(":value");
      assert.ok(await redo.isEnabled());
      await ids.fill("78");
      await ids.press("9");
      assert.equal(await ids.inputValue(), "789");
      assert.ok(await redo.isDisabled());
      await undo.press("Enter");
      assert.equal(await ids.inputValue(), ":value");
      assert.ok(await undo.isDisabled());
    }
    if (relation === "related_work") {
      await ids.fill("9007199254740993, :value");
      await page.locator('button[value="to_sql"]').press("Enter");
      assert.match(await page.locator("#studio-sql").inputValue(), /has_any_related_work\(work_id, 9007199254740993, :value\)/);
      await page.locator('button[value="to_blocks"]').press("Enter");
      assert.equal(await ids.inputValue(),"9007199254740993, :value");
      await ids.fill(":value");
      await ids.press("Tab");
    }
    if (relation === "subject" || relation === "agent") {
      const agent = relation === "agent";
      const prefix = agent ? "Ca" : "Ad";
      const path = base + "/equipe/relatorios/estudio/" + (agent ? "agentes" : "assuntos");
      const find = page.getByRole("searchbox",{name:agent ? "Find an Agent" : "Find a subject",exact:true});
      const options = page.locator("#" + relation + "-1-results button");
      const request = async control => {
        const pending = page.waitForResponse(path);
        await control.press("Enter");
        const response = await pending;
        assert.equal(response.status(),200);
        assert.equal(response.headers()["cache-control"],"no-store");
        const data = await response.json();
        return {matches:data[relation + "s"], more:data.more};
      };
      const csrf = await page.locator('#report-editor input[name="csrf"]').inputValue();
      const post = form => page.request.post(path,{form:{csrf,...form}});
      assert.equal((await post({prefix,csrf:"wrong"})).status(),403);
      assert.equal((await post({prefix:"A"})).status(),400);
      assert.equal((await post({ids:Array(17).fill("1").join(",")})).status(),400);
      await find.fill(prefix);
      let data = await request(find);
      if (data.more) {
        assert.equal(data.matches.length,8);
        const previous = new Set(data.matches.map(s => s.id));
        data = await request(page.getByRole("button",{name:agent ? "Next Agents" : "Next subjects",exact:true}));
        assert.ok(data.matches.length && data.matches.every(s => !previous.has(s.id)));
      }
      if (data.matches.length) {
        const {heading,id} = data.matches[0];
        assert.match(id,/^[1-9][0-9]*$/);
        assert.ok(heading.toLowerCase().startsWith(prefix.toLowerCase()));
        const title = heading + " (#" + id + ")";
        await page.getByRole("button",{name:title,exact:true}).waitFor();
        assert.equal(await options.first().textContent(),title);
        assert.ok(await options.first().evaluate(el => el === document.activeElement));
        await page.keyboard.press("Enter");
        assert.equal(await ids.inputValue(),id);
        assert.ok(await find.evaluate(el => el === document.activeElement));
        await page.locator("#studio-undo").press("Enter");
        assert.equal(await ids.inputValue(),":value");
        await page.locator("#studio-redo").press("Enter");
        assert.equal(await ids.inputValue(),id);
        if (agent) {
          await page.getByRole("button",{name:"Work credits any selected Agent as primary",exact:true}).press("Enter");
          await page.locator("#socket-1").press("Enter");
          assert.deepEqual(JSON.parse(await definition.inputValue()).filter,{has_any_primary_agent:id});
        }
        const remove = (agent ? "Remove Agent " : "Remove subject ") + title;
        await page.getByRole("button",{name:remove,exact:true}).press("Enter");
        if (agent) {
          await page.getByRole("button",{name:"Work credits any selected Agent",exact:true}).press("Enter");
          await page.locator("#socket-1").press("Enter");
        }
        assert.equal(await ids.inputValue(),":value");
      } else {
        const empty = agent ? "No other matching catalog Agents." : "No other matching catalog subjects.";
        await page.getByText(empty,{exact:true}).waitFor();
      }
    }
    if (choices) {
      const response = await choices;
      assert.equal(response.status(),200);
      assert.equal(response.headers()["cache-control"],"no-store");
      const {[relation + "s"]:terms,limit} = await response.json();
      const find = page.getByRole("searchbox",{name:"Find a " + relation,exact:true});
      if (terms.length) {
        const {code,id,label} = terms[0];
        assert.match(id,/^[1-9][0-9]*$/);
        assert.match(code,/^[a-z]{3}$/);
        await find.fill(code.toUpperCase());
        const option = page.locator("#" + relation + "-1-results button").first();
        await option.waitFor();
        assert.ok((await option.innerText()).endsWith("(" + code + ")"));
        await find.press("Enter");
        assert.ok(await option.evaluate(el => el === document.activeElement));
        await page.keyboard.press("Enter");
        assert.equal(await ids.inputValue(),id);
        assert.ok((await page.locator("#studio-status").innerText()).includes("(" + code + ")"));
        assert.ok(await find.evaluate(el => el === document.activeElement));
        await page.locator("#studio-undo").press("Enter");
        assert.equal(await ids.inputValue(),":value");
        await page.locator("#studio-redo").press("Enter");
        assert.equal(await ids.inputValue(),id);
        await page.getByRole("button",{name:new RegExp("^Remove " + relation + " ")}).press("Enter");
        assert.equal(await ids.inputValue(),":value");
        assert.match(await page.locator("#studio-status").innerText(),/^Removed/);
        await find.fill(label);
        await page.locator("#" + relation + "-1-results button").filter({hasText:"(" + code + ")"}).waitFor();
        await ids.fill(Array.from({length:limit},(_,i) => String(i + 1)).join(", "));
        assert.equal(await page.locator("#" + relation + "-1-results button").count(),0);
        await ids.fill(":value");
        await ids.press("Tab");
      } else {
        await page.getByText("No matching catalog " + relation + ".",{exact:true}).waitFor();
      }
    }
    await ids.fill("1, 2");
    await page.locator("#studio-undo").click();
    assert.equal(await ids.inputValue(),":value");
    await page.locator("#studio-redo").click();
    assert.equal(await ids.inputValue(),"1, 2");
    await page.locator('button[value="to_sql"]').click();
    const sql = await page.locator("#studio-sql").inputValue();
    assert.ok(sql.includes("FROM " + source) && sql.includes("has_any_" + relation + "(work_id, 1, 2)"));
    await page.locator('button[value="to_blocks"]').click();
    assert.equal(await ids.inputValue(),"1, 2");
    await page.locator('button[value="count"]').click();
    const total = Number(await page.locator('p[role="status"] strong').innerText());
    const pending = page.waitForEvent("download");
    await page.locator('button[value="full_json"]').click();
    const body = JSON.parse(await readFile(await (await pending).path(), "utf8"));
    assert.equal(body.rows.length,total);
    assert.equal(new Set(body.rows.map(row => row[0])).size,total);
    if (source === "instances_v1") {
      assert.equal(body.scope, "full_instances");
      assert.deepEqual(body.columns, ["instance_id", "work_id", "hub_id", "has_items"]);
      for (const [label, flag] of [["Without Items", 0], ["With Items", 1]]) {
        const chart = page.getByRole("meter", {name:label, exact:true});
        assert.equal(Number(await chart.getAttribute("value")), body.rows.filter(row => row[3] === flag).length);
      }
    }
    if (relation === "related_work") {
      await page.getByRole("button",{name:"Work has this relationship to another Work",exact:true}).press("Enter");
      await page.locator("#socket-1").press("Enter");
      const target = page.getByRole("textbox",{name:"Target Work ID",exact:true});
      const kind = page.getByRole("textbox",{name:/^Relationship code/});
      assert.equal(await target.inputValue(),"");
      assert.equal(await kind.inputValue(),"");
      await target.fill("9007199254740993");
      await target.press("Tab");
      assert.ok(await kind.evaluate(el => el === document.activeElement));
      const choice = page.getByRole("combobox",{name:"Relationship by name",exact:true});
      await kind.press("Tab");
      assert.ok(await choice.evaluate(el => el === document.activeElement));
      assert.deepEqual(await choice.locator("option").evaluateAll(options =>
        options.slice(1,-1).map(o => [o.value,o.textContent])), [
        ["1","translation of (1)"], ["2","adaptation of (2)"], ["3","part of (3)"],
        ["4","supplement to (4)"], ["5","continuation of (5)"]
      ]);
      await choice.press("ArrowDown");
      assert.equal(await kind.inputValue(),"1");
      await choice.press("ArrowDown");
      assert.ok(await choice.evaluate(el => el === document.activeElement));
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter,
        {has_work_relation:["9007199254740993","2"]});
      await page.locator("#studio-undo").press("Enter");
      assert.equal(await choice.inputValue(),"1");
      await page.locator("#studio-redo").press("Enter");
      assert.equal(await kind.inputValue(),"2");
      await page.locator('button[value="to_sql"]').press("Enter");
      assert.match(await page.locator("#studio-sql").inputValue(), /has_work_relation\(work_id, 9007199254740993, 2\)/);
      await page.locator('button[value="to_blocks"]').press("Enter");
      assert.equal(await choice.inputValue(),"2");
      await kind.fill("003");
      assert.equal(await choice.inputValue(),"3");
      await kind.fill("9007199254740995");
      assert.equal(await choice.inputValue(),"");
      await choice.press("End");
      assert.equal(await kind.inputValue(),":value");
      await page.locator("#studio-undo").press("Enter");
      assert.equal(await kind.inputValue(),"9007199254740995");
      assert.equal(await choice.inputValue(),"");
      await kind.fill("");
      await kind.press("Tab");
      await kind.fill(":value");
      assert.equal(await choice.inputValue(),":value");
      const link = {has_work_relation:["9007199254740993",":value"]};
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter,link);
      await page.locator("#studio-undo").press("Enter");
      assert.equal(await kind.inputValue(),"");
      await page.locator("#studio-redo").press("Enter");
      await page.locator('button[value="to_sql"]').press("Enter");
      assert.match(await page.locator("#studio-sql").inputValue(), /has_work_relation\(work_id, 9007199254740993, :value\)/);
      await page.locator('button[value="to_blocks"]').press("Enter");
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter,link);
      await page.getByRole("button",{name:"Work has any selected relationship kind",exact:true}).press("Enter");
      await page.locator("#socket-1").press("Enter");
      assert.equal(await target.count(),0);
      assert.equal(await kind.inputValue(),":value");
      assert.equal(await choice.count(),0);
      const group = page.getByRole("group",{name:"Relationship kinds",exact:true});
      const checkbox = name => group.getByRole("checkbox",{name,exact:true});
      const translation = checkbox("translation of (1)");
      const part = checkbox("part of (3)");
      const parameter = checkbox("Integer parameter (:value)");
      assert.ok(await parameter.isChecked());
      await kind.press("Tab");
      assert.ok(await translation.evaluate(el => el === document.activeElement));
      await translation.press("Space");
      assert.ok(await translation.evaluate(el => el === document.activeElement));
      assert.equal(await kind.inputValue(),"1");
      assert.ok(!await parameter.isChecked());
      await part.press("Space");
      assert.equal(await kind.inputValue(),"1, 3");
      await parameter.press("Space");
      assert.equal(await kind.inputValue(),"1, 3, :value");
      await page.locator("#studio-undo").press("Enter");
      assert.ok(!await parameter.isChecked());
      assert.equal(await kind.inputValue(),"1, 3");
      await page.locator("#studio-redo").press("Enter");
      assert.ok(await parameter.isChecked());
      await kind.fill("001, 9007199254740995, 1, :value");
      assert.ok(await translation.isChecked());
      assert.ok(!await part.isChecked());
      await translation.press("Space");
      assert.equal(await kind.inputValue(),"9007199254740995, :value");
      await part.press("Space");
      assert.equal(await kind.inputValue(),"9007199254740995, :value, 3");
      const full = Array.from({length:16},(_,i) => String(i+3)).join(", ");
      await kind.fill(full);
      assert.ok(await translation.isDisabled());
      assert.ok(await part.isEnabled());
      assert.equal(await kind.inputValue(),full);
      await part.press("Space");
      assert.ok(await translation.isEnabled());
      await kind.fill("1");
      await translation.press("Space");
      assert.equal(await kind.inputValue(),"");
      assert.ok(!await parameter.isChecked());
      await kind.fill("1, 3, :value");
      await part.press("Space");
      await page.locator("#studio-undo").press("Enter");
      const kinds = {has_any_relation_kind:"1, 3, :value"};
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter,kinds);
      await page.locator('button[value="to_sql"]').press("Enter");
      assert.match(await page.locator("#studio-sql").inputValue(), /has_any_relation_kind\(work_id, 1, 3, :value\)/);
      await page.locator('button[value="to_blocks"]').press("Enter");
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter,kinds);
      assert.ok(await translation.isChecked() && await part.isChecked() && await parameter.isChecked());
      await page.getByRole("button",{name:"Work links directly to any selected Work",exact:true}).press("Enter");
      await page.locator("#socket-1").press("Enter");
      assert.equal(await ids.inputValue(),":value");
    }
    if (name === "Works by subject") {
      await page.locator('button[value="to_sql"]').click();
      const query = page.locator("#studio-sql");
      await query.fill((await query.inputValue()).replace("has_any_subject(work_id, 1, 2)",
        "has_any_subject(work_id, 1) OR has_any_subject(work_id, 2)"));
      const pending = page.waitForRequest(base + "/equipe/relatorios/estudio/assuntos");
      await page.locator('button[value="to_blocks"]').click();
      const params = new URLSearchParams((await pending).postData());
      assert.equal(params.get("ids"), "1,2");
      assert.equal(await ids.count(),2);
    }
    if (relation === "agent") {
      const apply = async label => {
        await page.getByRole("button", {name:label, exact:true}).press("Enter");
        await page.locator("#socket-1").press("Enter");
      };
      await apply("Work credits any selected Agent as primary");
      assert.equal(await ids.inputValue(), "1, 2");
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {has_any_primary_agent:"1, 2"});
      await apply("Work has a contribution in any selected role");
      assert.equal(await page.getByRole("textbox", {name:/Catalog role IDs/}).inputValue(), ":value");
      await page.locator("#studio-undo").press("Enter");
      assert.equal(await ids.inputValue(), "1, 2");
      await apply("Work links directly to any selected Work");
      assert.equal(await page.getByRole("textbox", {name:/Catalog target Work IDs/}).inputValue(), ":value");
      await page.locator("#studio-undo").press("Enter");
      assert.equal(await ids.inputValue(), "1, 2");
      await apply("Work has content in any selected language");
      assert.equal(await page.getByRole("textbox", {name:/Catalog language IDs/}).inputValue(), ":value");
      await page.locator("#studio-undo").press("Enter");
      assert.equal(await ids.inputValue(), "1, 2");
      await apply("Work has any selected subject");
      assert.equal(await page.getByRole("textbox", {name:/Catalog subject IDs/}).inputValue(), ":value");
      await page.locator("#studio-undo").press("Enter");
      assert.equal(await ids.inputValue(), "1, 2");
      await page.locator('button[value="to_sql"]').click();
      assert.match(await page.locator("#studio-sql").inputValue(), /has_any_primary_agent\(work_id, 1, 2\)/);
      await page.locator('button[value="to_blocks"]').click();
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {has_any_primary_agent:"1, 2"});
      const download = page.waitForEvent("download");
      await page.locator('button[value="full_json"]').click();
      const primary = JSON.parse(await readFile(await (await download).path(), "utf8"));
      const primaryIds = new Set(primary.rows.map(row => row[0]));
      assert.deepEqual(primary.rows, body.rows.filter(row => primaryIds.has(row[0])));
      await apply("Work credits this Agent in this role");
      const creditAgent = page.getByRole("textbox",{name:"Bibliographic Agent ID",exact:true});
      const creditRole = page.getByRole("textbox",{name:"Contribution role ID",exact:true});
      assert.equal(await creditAgent.inputValue(),"");
      assert.equal(await creditRole.inputValue(),"");
      await creditAgent.fill("9007199254740993");
      await creditRole.fill(":value");
      const credit = {has_contribution:["9007199254740993",":value"]};
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter,credit);
      await page.locator("#studio-undo").press("Enter");
      assert.equal(await creditRole.inputValue(),"");
      await page.locator("#studio-redo").press("Enter");
      await page.locator('button[value="to_sql"]').press("Enter");
      assert.match(await page.locator("#studio-sql").inputValue(), /has_contribution\(work_id, 9007199254740993, :value\)/);
      await page.locator('button[value="to_blocks"]').press("Enter");
      assert.deepEqual(JSON.parse(await definition.inputValue()).filter,credit);
      await apply("Work credits any selected Agent as primary");
      assert.equal(await ids.inputValue(),":value");
      await ids.fill("1, 2");
      if (source === "works_v1") {
        await page.locator('button[value="to_sql"]').click();
        const query = page.locator("#studio-sql");
        await query.fill((await query.inputValue()).replace("has_any_primary_agent(work_id, 1, 2)",
          "(has_any_primary_agent(work_id, 1) OR has_any_agent(work_id, 2)) OR has_any_subject(work_id, 1)"));
        const batch = async route => {
          const request = await page.waitForRequest(base + "/equipe/relatorios/estudio/" + route);
          return new URLSearchParams(request.postData()).get("ids");
        };
        const agents = batch("agentes"), subjects = batch("assuntos");
        await page.locator('button[value="to_blocks"]').click();
        assert.equal(await agents,"1,2");
        assert.equal(await subjects,"1");
        assert.equal(await ids.count(),2);
      }
    }
    await newReport.click();
    await templates.click();
  }
  for (const {name,source,scope,columns,one,zero} of [
    {name:"Bibliographic Agents", source:"agents_v1", scope:"full_agents",
      columns:["agent_id","agent_kind","has_contributions"],
      one:"With Work contributions", zero:"Without Work contributions"},
    {name:"Catalog subjects", source:"subjects_v1", scope:"full_subjects",
      columns:["subject_id","subject_kind","thesaurus_id","is_uncontrolled","has_assignments"],
      one:"Assigned to Works", zero:"No Work assignments"},
  ]) {
    await page.getByRole("link", {name,exact:true}).press("Enter");
    const blocks = JSON.parse(await definition.inputValue());
    assert.deepEqual(blocks.columns, columns);
    assert.deepEqual(await page.locator("[data-field]").evaluateAll(nodes => nodes.map(el => el.dataset.field)), columns);
    await page.locator('button[value="to_sql"]').press("Enter");
    assert.ok((await page.locator("#studio-sql").inputValue()).endsWith("FROM " + source + "\nORDER BY " + columns[0]));
    assert.ok((await page.locator("[data-sql] .form-hint").innerText()).split(/[^a-z0-9_]/).includes(source));
    await page.locator('button[value="to_blocks"]').press("Enter");
    assert.deepEqual(JSON.parse(await definition.inputValue()), blocks);
    await page.locator('button[value="count"]').press("Enter");
    const total = Number(await page.locator('p[role="status"] strong').innerText());
    const flagged = Number(await page.getByRole("meter", {name:one,exact:true}).getAttribute("value"));
    const others = Number(await page.getByRole("meter", {name:zero,exact:true}).getAttribute("value"));
    const download = page.waitForEvent("download");
    await page.locator('button[value="full_json"]').press("Enter");
    const population = JSON.parse(await readFile(await (await download).path(), "utf8"));
    assert.equal(population.scope, scope);
    assert.deepEqual(population.columns, columns);
    assert.equal(population.rows.length, total);
    assert.equal(new Set(population.rows.map(row => row[0])).size, total);
    assert.equal(population.rows.filter(row => row.at(-1) === 1).length, flagged);
    assert.equal(flagged + others, total);
    await newReport.click();
    await templates.click();
  }
  for (const {name,scope,columns,one,zero} of [
    {name:"Contributions by Work", scope:"full_contributions",
      columns:["work_id","contribution_position","agent_id","role_id","is_primary"],
      one:"Primary contributions", zero:"Other contributions"},
    {name:"Subject assignments by Work", scope:"full_work_subjects",
      columns:["work_id","subject_position","subject_id","thesaurus_id","is_uncontrolled"],
      one:"Uncontrolled index terms", zero:"Subject headings"},
    {name:"Relationships between Works", scope:"full_work_relations",
      columns:["work_id","relation_position","relation_kind","related_work_id","relation_property","related_has_items"],
      one:"Links to Works with Items", zero:"Links to Works without Items"},
    {name:"Identifiers by Instance", scope:"full_instance_identifiers",
      columns:["instance_id","identifier_position","work_id","identifier_kind","identifier_class","is_first"],
      one:"First entries", zero:"Subsequent entries"},
    {name:"Languages by Work", scope:"full_work_languages",
      columns:["work_id","language_position","language_id","language_code","is_first"],
      one:"First entries", zero:"Subsequent entries"},
  ]) {
    await page.getByRole("link", {name,exact:true}).focus();
    await page.keyboard.press("Enter");
    const blocks = JSON.parse(await definition.inputValue());
    await page.locator('button[value="to_sql"]').click();
    assert.ok((await page.locator("#studio-sql").inputValue()).endsWith("ORDER BY " + columns.slice(0,2).join(", ")));
    await page.locator('button[value="to_blocks"]').click();
    assert.deepEqual(JSON.parse(await definition.inputValue()), blocks);
    await page.locator('button[value="count"]').click();
    const flagged = Number(await page.getByRole("meter", {name:one,exact:true}).getAttribute("value"));
    const others = Number(await page.getByRole("meter", {name:zero,exact:true}).getAttribute("value"));
    const download = page.waitForEvent("download");
    await page.locator('button[value="full_json"]').click();
    const detail = JSON.parse(await readFile(await (await download).path(), "utf8"));
    assert.equal(detail.scope, scope);
    assert.deepEqual(detail.columns, columns);
    assert.equal(detail.rows.filter(row => row.at(-1) === 1).length, flagged);
    assert.equal(detail.rows.length, flagged + others);
    assert.equal(new Set(detail.rows.map(row => row.slice(0,2).join(","))).size, detail.rows.length);
    if (scope === "full_work_languages") {
      assert.equal(flagged, new Set(detail.rows.map(row => row[0])).size);
      assert.ok(detail.rows.every(row => row[3] === null || /^[a-z]{3}$/.test(row[3])));
    }
    if (scope === "full_instance_identifiers") {
      assert.equal(blocks.version,12);
      assert.equal(flagged, new Set(detail.rows.map(row => row[0])).size);
      assert.ok(detail.rows.every(row => row[4] === (identifierClasses.get(row[3]) ?? null)));
    }
    const textField = columns.find(c => ["relation_property","language_code","identifier_class"].includes(c));
    if (textField) {
      for (const [op,options] of [["equal",columns.filter(c => c !== textField)],["is_null",[textField]]]) {
        await page.locator('[data-op="' + op + '"]').press("Enter");
        await page.locator("#socket-1").press("Enter");
        const picker = page.getByRole("combobox", {name:"Field · Condition 1",exact:true});
        assert.deepEqual(await picker.locator("option").evaluateAll(nodes => nodes.map(el => el.value)),options);
        await page.locator("#studio-undo").press("Enter");
        assert.deepEqual(JSON.parse(await definition.inputValue()),blocks);
      }
    }
    await page.locator('button[value="browse"]').click();
    if (detail.rows.length > 100) {
      assert.equal(Number(await page.locator('input[name="after_position"]').inputValue()), detail.rows[99][1]);
      const next = page.locator('form:has(input[name="after_position"])');
      assert.equal(Number(await next.locator('[name="after"]').inputValue()), detail.rows[99][0]);
      assert.equal(await next.locator('[name="id"]').inputValue(),"0");
      const editor = page.locator("#report-editor");
      const parameter = editor.locator('[name="value"]');
      const initial = await parameter.inputValue();
      await parameter.fill(initial === "2" ? "3" : "2");
      assert.ok(await next.locator("button").isDisabled());
      await parameter.fill(initial);
      await editor.locator('[name="name"]').fill("Pending draft");
      await editor.locator('[name="mode"]').selectOption("sql");
      assert.ok(await next.locator("button").isDisabled());
      await editor.locator("#studio-sql").fill("SELECT item_id FROM inventory_v1");
      await editor.locator('[name="mode"]').selectOption("blocks");
      await editor.locator('details:has([name="csv_bom"]) summary').click();
      await editor.locator('[name="csv_bom"]').check();
      assert.ok(await next.locator("button").isEnabled());
      await next.locator("button").press("Enter");
      assert.equal(await editor.locator('[name="name"]').inputValue(), "Pending draft");
      assert.equal(await editor.locator("#studio-sql").inputValue(), "SELECT item_id FROM inventory_v1");
      assert.ok(await editor.locator('[name="csv_bom"]').isChecked());
      assert.equal(await page.locator('#report-editor [name="id"]').inputValue(),"0");
      assert.deepEqual(await page.locator(".studio-table tbody tr").first().locator("td").allTextContents(),
        detail.rows[100].map(value => value === null ? "NULL" : String(value)));
    }
    await newReport.click();
    await templates.click();
  }
  await page.getByRole("link", {name:"Item bibliographic relationships"}).click();
  const bibliographic = JSON.parse(await definition.inputValue());
  assert.equal(bibliographic.version, 2);
  assert.deepEqual(bibliographic.columns, ["item_id","instance_id","work_id","hub_id"]);
  await page.getByRole("button", {name:"Run preview"}).click();
  await page.waitForSelector("#preview-title");
  assert.deepEqual(await page.locator(".studio-table thead th").allTextContents(), bibliographic.columns);
  const fullBibliography = page.waitForEvent("download");
  await page.locator('button[value="full_json"]').click();
  const exportedBibliography = JSON.parse(await readFile(await (await fullBibliography).path(), "utf8"));
  assert.deepEqual(exportedBibliography.columns, bibliographic.columns);
  assert.equal(exportedBibliography.rows.length, new Set(exportedBibliography.rows.map(row => row[0])).size);
  await page.locator('button[value="to_sql"]').click();
  assert.match(await page.locator("#studio-sql").inputValue(), /FROM inventory_v2/);
  await page.locator('button[value="to_blocks"]').click();
  assert.deepEqual(JSON.parse(await definition.inputValue()), bibliographic);
  await page.locator('input[name="name"]').fill("BIBFRAME " + crypto.randomUUID());
  await page.locator('button[value="save"]').click();
  await page.waitForURL(/\?id=\d+$/);
  assert.deepEqual(JSON.parse(await definition.inputValue()), bibliographic);
  assert.equal(await page.locator("[data-field=hub_id]").count(), 1);
  for (const [block, symbol] of [["is_null", "IS NULL"], ["is_not_null", "IS NOT NULL"]]) {
    const search = page.locator("#studio-operator-search");
    await page.getByRole("combobox", {name:"Compare a field"}).selectOption("hub_id");
    assert.equal(await page.locator("[data-presence]:visible").count(), 2);
    assert.equal(await page.locator("[data-flag][data-op]:visible").count(), 0);
    await search.fill(symbol.toLowerCase());
    await search.press("Enter");
    assert.equal(await page.locator(":focus").getAttribute("data-op"), block);
    await page.keyboard.press("Enter");
    await page.locator("#socket-1").press("Enter");
    assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {[block]:"hub_id"});
    assert.deepEqual(await page.locator("#field-1 option").evaluateAll(nodes => nodes.map(el => el.value)), ["hub_id"]);
    assert.ok(!(await page.locator("#studio-tree").innerText()).includes(":value"));
    await page.locator('button[value="to_sql"]').click();
    assert.ok((await page.locator("#studio-sql").inputValue()).includes("WHERE hub_id " + symbol));
    await page.locator('button[value="to_blocks"]').click();
    const download = page.waitForEvent("download");
    await page.locator('button[value="full_json"]').click();
    const filtered = JSON.parse(await readFile(await (await download).path(), "utf8"));
    assert.deepEqual(filtered.rows, exportedBibliography.rows.filter(row => (row[3] === null) === (block === "is_null")));
  }
  await newReport.click();
  await templates.click();
  const branchChoice = page.getByRole("combobox", {name:"Branch", exact:true});
  const branchNames = new Map(await branchChoice.evaluate(select =>
    Array.from(select.options, option => [Number(option.value), option.textContent])));
  const labeledRows = rows => rows.map(([id,...values]) => [id + " · " + branchNames.get(id), ...values.map(String)]);
  const summaryCells = () => page.locator(".studio-table tbody tr").evaluateAll(rows =>
    rows.map(tr => Array.from(tr.cells, td => td.textContent)));
  await branchChoice.selectOption("1");
  const findTemplate = page.getByRole("searchbox", {name:"Find a template"});
  assert.equal(await findTemplate.count(), 1);
  const templateChoices = page.locator("#studio-templates :is(a,button):visible");
  const offeredTemplates = await templateChoices.allTextContents();
  const templateStatus = page.locator("#studio-template-status");
  await findTemplate.fill("  ROLE   contribútion ");
  assert.deepEqual(await templateChoices.allTextContents(), [
    "Works by contribution role", "Instances by contribution role", "Items by contribution role"
  ]);
  assert.equal(await templateStatus.innerText(), "Matching templates: 3");
  assert.ok(await branchChoice.isHidden());
  assert.ok(await page.locator("#branch-summary-hint").isHidden());
  await findTemplate.press("Enter");
  assert.equal(await page.locator(":focus").innerText(), "Works by contribution role");
  await findTemplate.fill("no such template");
  await findTemplate.press("Enter");
  assert.equal(await templateChoices.count(), 0);
  assert.match(await templateStatus.innerText(), /No matching templates/);
  assert.ok(await findTemplate.evaluate(el => document.activeElement === el));
  await findTemplate.press("Escape");
  assert.deepEqual(await templateChoices.allTextContents(), offeredTemplates);
  await findTemplate.fill("owning holdings");
  assert.deepEqual(await templateChoices.allTextContents(), ["Holdings by owning branch"]);
  assert.ok(await page.locator("#branch-summary-hint").isVisible());
  await page.getByRole("button", {name:"Clear template search"}).press("Enter");
  assert.ok(await findTemplate.evaluate(el => document.activeElement === el));
  assert.deepEqual(await templateChoices.allTextContents(), offeredTemplates);
  await findTemplate.fill("items owning");
  assert.deepEqual(await templateChoices.allTextContents(), ["Items by owning branch"]);
  await findTemplate.press("Enter");
  assert.ok(await branchChoice.evaluate(el => document.activeElement === el));
  assert.equal(await branchChoice.inputValue(), "1");
  await page.getByRole("button", {name:"Items by owning branch"}).click();
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {equal:"home_branch_id"});
  await page.getByRole("button", {name:"Run preview"}).click();
  await page.waitForSelector("#preview-title");
  for (const branch of await page.locator(".studio-table tbody td:nth-child(3)").allTextContents()) {
    assert.equal(branch, "1");
  }
  await page.getByText("CSV options", {exact:true}).click();
  await page.getByLabel("Use a semicolon separator").check();
  await page.getByLabel("Include a UTF-8 byte order mark (BOM)").check();
  await page.locator('input[name="value"]').fill("-1");
  await page.getByRole("button", {name:"Count all matching items"}).click();
  assert.equal(await page.getByRole("status").filter({hasText:"Matching items:"}).innerText(), "Matching items: 0");
  for (const name of ["Not withdrawn", "Withdrawn"]) {
    assert.equal(await page.getByRole("meter", {name, exact:true}).getAttribute("value"), "0");
  }
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {equal:"home_branch_id"});
  assert.equal(await page.locator('input[name="value"]').inputValue(), "-1");
  const expectedCsv = "\uFEFF" + JSON.parse(await definition.inputValue()).columns.join(";") + "\r\n";
  for (const action of ["csv", "full_csv"]) {
    const download = page.waitForEvent("download");
    await page.locator('button[value="' + action + '"]').click();
    assert.equal(await readFile(await (await download).path(), "utf8"), expectedCsv);
  }
  await newReport.click();
  await templates.click();
  await page.getByRole("combobox", {name:"Branch", exact:true}).selectOption("1");
  await page.getByRole("button", {name:"Items by holding branch"}).click();
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {equal:"holding_branch_id"});
  await page.getByRole("button", {name:"Run preview"}).click();
  await page.waitForSelector("#preview-title");
  for (const branch of await page.locator(".studio-table tbody td:nth-child(4)").allTextContents()) {
    assert.equal(branch, "1");
  }
  await newReport.click();
  await templates.click();
  await page.getByRole("link", {name:"Withdrawn items"}).click();
  assert.equal(await page.locator('select[name="mode"]').inputValue(), "sql");
  await page.getByRole("button", {name:"Run preview"}).click();
  await page.waitForSelector("#preview-title");
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {is_yes:"withdrawn"});
  const findFlag = page.locator("#studio-operator-search");
  const widths = () => page.locator("#studio-palette button").evaluateAll(buttons => buttons.map(b => b.offsetWidth));
  const originalWidths = await widths();
  await findFlag.fill("= 0");
  await findFlag.press("Enter");
  assert.equal(await page.locator(":focus").getAttribute("data-op"), "is_no");
  await page.keyboard.press("Enter");
  await page.locator("#socket-1").press("Enter");
  assert.equal(await page.locator(":focus").getAttribute("id"), "socket-1");
  assert.deepEqual(await page.locator("#field-1 option").evaluateAll(nodes => nodes.map(el => el.value)), ["withdrawn"]);
  assert.ok(!(await page.locator("#studio-tree").innerText()).includes(":value"));
  await page.locator("#studio-undo").press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {is_yes:"withdrawn"});
  await page.locator("#studio-redo").press("Enter");
  await findFlag.fill("");
  const selectedOp = page.locator('#studio-palette button[aria-pressed="true"]');
  assert.equal(await selectedOp.getAttribute("data-op"), "is_no");
  assert.equal(await selectedOp.evaluate(el => getComputedStyle(el).textDecorationLine), "underline");
  assert.deepEqual(await widths(), originalWidths);
  await page.locator('[data-op="and"]').press("Enter");
  await page.locator("#socket-1").press("Enter");
  await page.locator('[id="field-1.2"]').selectOption("home_branch_id");
  const byBranch = {and:[{is_no:"withdrawn"},{equal:"home_branch_id"}]};
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, byBranch);
  await page.locator('button[value="to_sql"]').press("Enter");
  assert.match(await page.locator("#studio-sql").inputValue(), /WHERE \(withdrawn = 0\) AND \(home_branch_id = :value\)/);
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, byBranch);
  await page.locator('select[name="mode"]').selectOption("sql");
  await page.locator("#studio-sql").fill("SELECT count(*) AS item_id, sum(item_id) AS withdrawn FROM inventory_v1 WHERE item_id < 0");
  await page.getByRole("button", {name:"Run preview"}).click();
  await page.getByRole("columnheader", {name:"withdrawn", exact:true}).waitFor();
  assert.deepEqual(await page.locator(".studio-table thead th").allTextContents(), ["item_id","withdrawn"]);
  assert.deepEqual(await page.locator(".studio-table tbody td").allTextContents(), ["0","NULL"]);
  const jsonDownload = page.waitForEvent("download");
  await page.locator('button[value="json"]').click();
  const savedPreview = JSON.parse(await readFile(await (await jsonDownload).path(), "utf8"));
  assert.deepEqual(savedPreview.columns, ["item_id","withdrawn"]);
  assert.deepEqual(savedPreview.rows, [[0,null]]);
  const mixedFilter = "withdrawn = :value OR home_branch_id = :value AND NOT item_id = :value";
  await page.locator("#studio-sql").fill("SELECT item_id FROM inventory_v1 WHERE " + mixedFilter + " ORDER BY item_id");
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {
    or:[{equal:"withdrawn"}, {and:[{equal:"home_branch_id"}, {not:{equal:"item_id"}}]}]
  });
  await page.locator('button[value="to_sql"]').press("Enter");
  assert.equal(await page.locator("#studio-sql").inputValue(),
    "SELECT item_id\nFROM inventory_v1\nWHERE (withdrawn = :value) OR ((home_branch_id = :value) AND (NOT (item_id = :value)))\nORDER BY item_id");
  const incomplete = "SELECT item_id FROM inventory_v1 WHERE " + mixedFilter + " OR NOT";
  const beforeRefusal = await definition.inputValue();
  await page.locator("#studio-sql").fill(incomplete);
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.match(await page.getByRole("alert").innerText(), /NOT first, then AND, then OR/);
  assert.equal(await page.locator("#studio-sql").inputValue(), incomplete);
  assert.equal(await definition.inputValue(), beforeRefusal);
  await newReport.click();
  const operatorSearch = page.getByRole("searchbox", {name:"Find an operator"});
  const visibleOperators = page.locator(".studio-palette button:visible");
  const beforeSearch = await definition.inputValue();
  // A filtered-out selection disables Apply. History must still restore keyboard focus.
  await page.locator('[data-op="is_yes"]').press("Enter");
  await page.locator("#socket-1").press("Enter");
  await operatorSearch.fill("no such operator");
  await page.locator("#studio-undo").press("Enter");
  assert.ok(await operatorSearch.evaluate(el => el === document.activeElement));
  await page.locator("#studio-redo").press("Enter");
  assert.ok(await operatorSearch.evaluate(el => el === document.activeElement));
  await page.locator("#studio-tree").getByRole("button", {name:"Remove"}).press("Enter");
  assert.ok(await operatorSearch.evaluate(el => el === document.activeElement));
  assert.equal(JSON.parse(await definition.inputValue()).filter, null);
  await page.locator("#studio-undo").press("Enter");
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await definition.inputValue(), beforeSearch);
  const compareField = page.getByRole("combobox", {name:"Compare a field", exact:true});
  await operatorSearch.press("Escape");
  assert.deepEqual(await compareField.locator("option").evaluateAll(os => os.map(o => o.value)), ["", ...v1Fields]);
  await page.setViewportSize({width:390, height:840});
  const fieldBox = await compareField.boundingBox();
  const searchBox = await operatorSearch.boundingBox();
  assert.ok(fieldBox.height >= 36 && fieldBox.x + fieldBox.width <= 390);
  assert.ok(searchBox.y >= fieldBox.y + fieldBox.height);
  await page.setViewportSize({width:1366, height:768});
  await compareField.selectOption("home_branch_id");
  assert.equal(await visibleOperators.count(), 6);
  assert.equal(await definition.inputValue(), beforeSearch);
  await operatorSearch.fill("= 1");
  assert.equal(await visibleOperators.count(), 0);
  await compareField.selectOption("withdrawn");
  assert.equal(await visibleOperators.count(), 1);
  await operatorSearch.press("Enter");
  await page.keyboard.press("Enter");
  await page.locator("#socket-1").press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {is_yes:"withdrawn"});
  await compareField.selectOption("home_branch_id");
  await operatorSearch.fill("<=");
  await page.locator('[data-op="less_or_equal"]').dragTo(page.locator("#socket-1"));
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {less_or_equal:"home_branch_id"});
  await operatorSearch.press("Escape");
  assert.equal(await compareField.inputValue(), "");
  assert.equal(await operatorSearch.inputValue(), "");
  assert.ok(await operatorSearch.evaluate(el => el === document.activeElement));
  await page.locator("#studio-undo").press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {is_yes:"withdrawn"});
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await definition.inputValue(), beforeSearch);
  await operatorSearch.fill("<=");
  assert.deepEqual(await visibleOperators.allTextContents(), ["At most the parameter"]);
  await operatorSearch.press("Enter");
  assert.equal(await page.locator(":focus").getAttribute("data-op"), "less_or_equal");
  await page.keyboard.press("Enter");
  await page.locator("#socket-1").click();
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter, {less_or_equal:"withdrawn"});
  await page.locator("#studio-undo").click();
  await operatorSearch.fill("no such operator");
  await operatorSearch.press("Enter");
  assert.equal(await visibleOperators.count(), 0);
  assert.ok(await page.getByText("No matching operators.", {exact:true}).isVisible());
  assert.ok(await page.locator("#socket-1").isDisabled());
  await operatorSearch.fill("bOtH");
  assert.deepEqual(await visibleOperators.allTextContents(), ["Both (AND)"]);
  await operatorSearch.fill("");
  assert.equal(await visibleOperators.count(), 11);
  assert.equal(await definition.inputValue(), beforeSearch);
  await page.locator('[data-op="and"]').focus();
  await page.keyboard.press("Enter");
  await page.locator('[id="socket-1"]').focus();
  await page.keyboard.press("Enter");
  assert.equal(JSON.parse(await definition.inputValue()).filter.and.length, 2);
  const secondSocket = page.locator('[id="socket-1.2"]');
  await secondSocket.scrollIntoViewIfNeeded();
  await page.locator('[data-op="not"]').dragTo(secondSocket);
  assert.ok(JSON.parse(await definition.inputValue()).filter.and[1].not);
  await page.click("#studio-undo");
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter.and[1], {equal:"withdrawn"});
  await page.click("#studio-redo");
  await page.locator('[id="field-1.2.1"]').selectOption("item_id");
  await page.locator('[id="socket-1.2"]').scrollIntoViewIfNeeded();
  await page.locator('[data-op="less_or_equal"]').click();
  await page.locator('[id="socket-1.2.1"]').click();
  assert.deepEqual(JSON.parse(await definition.inputValue()).filter.and[1].not, {less_or_equal:"item_id"});
  await shot("blocks");
  await page.locator('input[name="name"]').fill(title);
  await page.locator('button[value="save"]').click();
  await page.waitForURL(/\?id=\d+/);
  assert.ok(JSON.parse(await definition.inputValue()).filter.and[1].not);
  await page.locator('button[value="to_sql"]').click();
  const generated = await page.locator("#studio-sql").inputValue();
  assert.match(generated, /item_id <= :value/);
  assert.match(generated, /ORDER BY item_id$/);
  await page.locator('button[value="to_blocks"]').click();
  assert.ok(JSON.parse(await definition.inputValue()).filter.and[1].not);
  await page.locator('button[value="html"]').click();
  await page.waitForSelector("#preview-title");
  assert.ok(await page.locator(".studio-table tbody tr").count() <= 100);
  await page.locator("#preview-title").scrollIntoViewIfNeeded();
  await shot("preview");
  const outdated = page.locator("#studio-outdated");
  assert.equal(await outdated.textContent(), "");
  await findColumn.fill("branch");
  assert.equal(await outdated.textContent(), "");
  await findColumn.press("Escape");
  await operatorSearch.fill("both");
  assert.equal(await outdated.textContent(), "");
  await operatorSearch.press("Escape");
  await page.locator('[data-op="not"]').press("Enter");
  await page.locator("#socket-1").press("Enter");
  assert.match(await outdated.textContent(), /previous run/);
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await outdated.textContent(), "");
  await page.locator("#studio-redo").press("Enter");
  assert.match(await outdated.textContent(), /previous run/);
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await outdated.textContent(), "");
  await page.getByText("SQL generated from these blocks", {exact:true}).click();
  const shownSql = page.getByRole("textbox", {name:"SQL generated from these blocks"});
  assert.equal(await shownSql.inputValue(), generated);
  assert.match(generated, /\nFROM inventory_v1\nWHERE .*:value.*\nORDER BY item_id$/);
  await context.grantPermissions(["clipboard-read", "clipboard-write"], {origin:new URL(base).origin});
  const copySql = page.getByRole("button", {name:"Copy SQL"});
  await copySql.click();
  await page.getByText("SQL copied.", {exact:true}).waitFor();
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), generated);
  await page.evaluate(() => Object.defineProperty(navigator, "clipboard", {value:undefined, configurable:true}));
  await copySql.click();
  await page.getByText("SQL selected. Use your device’s Copy command.", {exact:true}).waitFor();
  assert.equal(await shownSql.evaluate(el => el.value.substring(el.selectionStart, el.selectionEnd)), generated);
  assert.ok(await shownSql.evaluate(el => document.activeElement === el));
  await page.locator('select[name="mode"]').selectOption("sql");
  await page.locator("#studio-sql").scrollIntoViewIfNeeded();
  await page.emulateMedia({ colorScheme:"dark" });
  await page.locator("#studio-sql").fill("SELECT home_branch_id,\n  count(*) FROM inventory_v1 GROUP BY home_branch_id ORDER BY home_branch_id");
  const originalSql = await page.locator("#studio-sql").inputValue();
  const originalBlocks = await definition.inputValue();
  await page.locator('button[value="to_blocks"]').click();
  assert.match(await page.getByRole("alert").innerText(), /aggregate/i);
  assert.equal(await page.locator("#studio-sql").inputValue(), originalSql);
  assert.equal(await definition.inputValue(), originalBlocks);
  const location = page.getByRole("link", {name:"Line 2, column 3", exact:true});
  await location.focus();
  await location.press("Enter");
  assert.deepEqual(await page.locator("#studio-sql").evaluate(el =>
    [document.activeElement === el, el.selectionStart, el.selectionEnd]),
    [true, originalSql.indexOf("count"), originalSql.indexOf("count")]);
  const plainContext = await browser.newContext({javaScriptEnabled:false, storageState:await context.storageState()});
  try {
    const plainPage = await plainContext.newPage();
    await plainPage.goto(base + "/equipe/relatorios/estudio/modelos");
    assert.ok(await plainPage.locator("#studio-template-search").isHidden());
    assert.deepEqual(await plainPage.locator("#studio-templates :is(a,button):visible").allTextContents(), offeredTemplates);
    await plainPage.goto(base + "/equipe/relatorios/estudio");
    await plainPage.locator('select[name="mode"]').selectOption("sql");
    await plainPage.locator("#studio-sql").fill(originalSql);
    await plainPage.locator('button[value="to_blocks"]').click();
    await plainPage.getByRole("link", {name:"Line 2, column 3", exact:true}).click();
    await plainPage.waitForURL("**#studio-sql");
    assert.equal(await plainPage.locator("#studio-sql").inputValue(), originalSql);
  } finally {
    await plainContext.close();
    await page.bringToFront();
  }
  await shot("sql");
  await page.locator('button[value="html"]').click();
  await page.waitForSelector("#preview-title");
  const downloaded = page.waitForEvent("download");
  await page.locator('button[value="xlsx"]').click();
  assert.equal((await downloaded).suggestedFilename(),"inventory-preview.xlsx");
  const savedSql = await page.locator("#studio-sql").inputValue();
  await page.locator('button[value="save"]').click();
  await page.getByRole("link", {name:"Revision history"}).click();
  assert.equal(await page.locator("main pre code").textContent(), savedSql);
  const share = page.getByRole("button", {name:"Share as draft"});
  await page.getByLabel("Staff login", {exact:true}).press("Tab");
  assert.ok(await share.evaluate(button => button === document.activeElement));
  await page.getByRole("link", {name:"1", exact:true}).click();
  await page.waitForURL(/\?revision=1$/);
  assert.equal(await share.count(), 0);
  const oldBlocks = JSON.parse(await page.locator("main pre code").textContent());
  assert.ok(oldBlocks.filter.and[1].not);
  const definitionDownload = page.waitForEvent("download");
  await page.getByRole("link", {name:"Download definition"}).click();
  const file = await definitionDownload;
  assert.equal(file.suggestedFilename(), "report-definition.json");
  const historyUrl = page.url();
  await page.getByRole("link", {name:"Make a copy"}).click();
  assert.equal(await page.locator('input[name="name"]').inputValue(), "");
  assert.deepEqual(JSON.parse(await definition.inputValue()), oldBlocks);
  const copyName = "Circulação " + crypto.randomUUID();
  await page.locator('input[name="name"]').fill(copyName);
  await page.locator('button[value="save"]').click();
  await page.waitForURL(/\?id=\d+$/);
  assert.equal(await page.locator('input[name="revision"]').inputValue(), "1");
  assert.equal(await page.locator('input[name="name"]').inputValue(), copyName);
  await page.goto(historyUrl);
  await page.getByRole("link", {name:"Open current report"}).click();
  assert.equal(await page.locator('input[name="revision"]').inputValue(), "2");
  assert.equal(await page.locator("#studio-sql").inputValue(), savedSql);
  await page.locator('button[value="html"]').press("Enter");
  await page.waitForSelector("#preview-title");
  await page.getByRole("link", {name:"New report / My reports"}).click();
  const runs = page.locator("#studio-runs");
  await runs.locator("summary").press("Enter");
  await runs.locator("tbody tr").first().getByRole("link", {name:/Revision history.*Revision 2/}).press("Enter");
  await page.waitForURL(/\/historico\?revision=2$/);
  assert.equal(await page.locator("main pre code").textContent(), savedSql);
  await page.goto(base + "/equipe/relatorios/estudio");
  await page.getByRole("link", {name:title,exact:true}).waitFor();
  await page.setViewportSize({width:1920,height:1080});
  await shot("library");
  const titleSearch = page.getByRole("searchbox", {name:"Search reports"});
  await titleSearch.fill(copyName.replace("Circulação", "CIRCULACAO"));
  await titleSearch.press("Enter");
  const singleMatch = page.getByRole("table", {name:"1 report found. Page 1 of 1.", exact:true});
  await singleMatch.getByRole("link", {name:copyName, exact:true}).waitFor();
  const clearLibrary = page.locator("#studio-library").getByRole("link", {name:"Clear filters"});
  assert.ok(await clearLibrary.isVisible());
  await page.goto(base + "/equipe/relatorios/estudio?q=missing&category=empty&method=sql&favorites=true&order=recent&page_size=50&page=3");
  await page.getByText("No saved report matches this search.").waitFor();
  await clearLibrary.press("Enter");
  await page.waitForURL("**#studio-library");
  assert.deepEqual(Object.fromEntries(new URL(page.url()).searchParams), {order:"recent", page_size:"50"});
  assert.equal(await clearLibrary.count(), 0);
  assert.equal(await titleSearch.inputValue(), "");
  await page.getByRole("link", {name:copyName, exact:true}).waitFor();
  await page.getByRole("link", {name:title, exact:true}).waitFor();
  await titleSearch.fill(title);
  await page.getByRole("button", {name:"Search reports"}).click();
  const recent = page.locator("#studio-runs");
  await recent.locator("summary").press("Enter");
  assert.equal(await recent.locator("tbody tr").count(), 20);
  assert.ok(await recent.getByText("XLSX", {exact:true}).first().isVisible());
  assert.ok(!(await recent.innerText()).includes(savedSql));
  const found = page.locator("#studio-library table tbody tr");
  assert.equal(await found.count(), 1);
  const draftTitle = page.locator('#report-editor [name="name"]');
  await draftTitle.fill("Unsaved draft");
  const categoryInput = found.locator('input[name="category"]');
  const categoryFilter = page.locator('#studio-library select[name="category"]');
  const filters = page.locator("#studio-library form[method=get]");
  const librarySearch = filters.locator('[name="q"]');
  await filters.locator('[name="page_size"]').selectOption("50");
  await filters.locator('[name="order"]').selectOption("recent");
  // Let the user keep editing while a preference request is in flight.
  async function holdPreference(path) {
    let release;
    const pending = new Promise(resolve => { release = resolve; });
    await page.route("**/estudio/" + path + "?*", async route => {
      await pending;
      await route.continue();
    }, {times:1});
    return release;
  }
  const label = "Catalog & research";
  const libraryStatus = page.locator('#studio-library [role="status"]');
  const saveCategory = found.getByRole("button", {name:/Save category/});
  const favoriteButton = found.getByRole("button", {name:/Add to favorites/});
  const categoryPosts = [];
  const countCategory = request => {
    if (request.method() === "POST" && request.url().includes("/estudio/categoria?")) categoryPosts.push(request.url());
  };
  page.on("request", countCategory);
  const releaseCategory = await holdPreference("categoria");
  await categoryInput.fill(label);
  await categoryInput.press("Enter");
  assert.match(await libraryStatus.textContent(), /Saving/);
  assert.ok(await saveCategory.isDisabled());
  assert.ok(await favoriteButton.isDisabled());
  await categoryInput.fill("New category");
  await categoryInput.press("Enter");
  assert.match(await libraryStatus.textContent(), /not sent/);
  await categoryInput.evaluate(el => el.setSelectionRange(0, 3, "backward"));
  releaseCategory();
  await categoryFilter.locator("option", {hasText:label}).waitFor({state:"attached"});
  assert.ok(await categoryInput.evaluate(node => node === document.activeElement));
  page.off("request", countCategory);
  assert.equal(categoryPosts.length, 1);
  assert.ok(await saveCategory.isEnabled());
  assert.ok(await favoriteButton.isEnabled());
  assert.match(await libraryStatus.textContent(), /Category updated\. .*not sent/);
  assert.equal(await categoryInput.inputValue(), "New category");
  assert.deepEqual(await categoryInput.evaluate(el =>
    [el.selectionStart, el.selectionEnd, el.selectionDirection]), [0, 3, "backward"]);
  await page.keyboard.type("Edited");
  assert.equal(await categoryInput.inputValue(), "Edited category");
  await categoryInput.fill(label);
  assert.equal(await filters.locator('[name="page_size"]').inputValue(), "50");
  assert.equal(await filters.locator('[name="order"]').inputValue(), "recent");
  assert.equal(await draftTitle.inputValue(), "Unsaved draft");
  await page.route("**/estudio/favorito?*", route => route.fulfill({status:503}), {times:1});
  await favoriteButton.press("Enter");
  await libraryStatus.filter({hasText:"Could not update"}).waitFor();
  assert.ok(await saveCategory.isEnabled());
  assert.ok(await favoriteButton.isEnabled());
  await favoriteButton.press("Enter");
  const removeFavorite = found.getByRole("button", {name:/Remove from favorites/});
  await removeFavorite.waitFor();
  assert.equal(await libraryStatus.textContent(), "Report added to favorites.");
  assert.ok(await removeFavorite.evaluate(node => node === document.activeElement));
  assert.equal(await draftTitle.inputValue(), "Unsaved draft");
  const favorites = page.getByRole("checkbox", {name:"Favorites only"});
  assert.equal(await categoryInput.inputValue(), label);
  await categoryFilter.selectOption({label});
  await favorites.check();
  await filters.locator('[name="method"]').selectOption("blocks");
  const releaseFavorite = await holdPreference("favorito");
  await removeFavorite.press("Enter");
  await librarySearch.fill("Next search");
  await librarySearch.evaluate(el => el.setSelectionRange(1, 4));
  releaseFavorite();
  const addFavorite = found.getByRole("button", {name:/Add to favorites/});
  await addFavorite.waitFor();
  assert.equal(await librarySearch.inputValue(), "Next search");
  assert.deepEqual(await librarySearch.evaluate(el =>
    [document.activeElement === el, el.selectionStart, el.selectionEnd]), [true, 1, 4]);
  assert.ok(await favorites.isChecked());
  assert.equal(await categoryFilter.inputValue(), label);
  assert.equal(await filters.locator('[name="method"]').inputValue(), "blocks");
  await librarySearch.fill(title);
  await filters.locator('[name="method"]').selectOption("");
  await favorites.uncheck();
  await addFavorite.press("Enter");
  await removeFavorite.waitFor();
  await draftTitle.clear();
  await favorites.press("Space");
  await page.getByRole("button", {name:"Search reports"}).click();
  await removeFavorite.press("Enter");
  await found.waitFor({state:"detached"});
  assert.equal(await libraryStatus.textContent(), "Report removed from favorites.");
  assert.ok(await favorites.isChecked());
  assert.equal(await categoryFilter.inputValue(), label);
  assert.ok(await favorites.evaluate(node => node === document.activeElement));
  await favorites.press("Space");
  await page.getByRole("button", {name:"Search reports"}).click();
  await categoryInput.clear();
  await found.getByRole("button", {name:/Save category/}).press("Enter");
  await found.waitFor({state:"detached"});
  assert.equal(await libraryStatus.textContent(), "Category updated.");
  assert.equal(await categoryFilter.inputValue(), label);
  assert.ok(await categoryFilter.evaluate(node => node === document.activeElement));
  await categoryFilter.selectOption("");
  await page.getByRole("button", {name:"Search reports"}).click();
  assert.equal(await categoryInput.inputValue(), "");
  await found.getByRole("link", {name:"Make a copy"}).click();
  assert.equal(await page.locator("#studio-sql").inputValue(), savedSql);
  assert.equal(await page.locator('input[name="id"]').inputValue(), "0");
  await page.getByText("Import definition", {exact:true}).click();
  await page.locator('input[type="file"]').setInputFiles(await file.path());
  await page.getByRole("button", {name:"Open as draft"}).click();
  assert.deepEqual(JSON.parse(await definition.inputValue()), oldBlocks);
  assert.equal(await page.locator('input[name="id"]').inputValue(), "0");
  assert.equal(await page.locator('input[name="name"]').inputValue(), title);
  await page.locator('input[name="name"]').fill("Imported " + crypto.randomUUID());
  await page.locator('button[value="save"]').click();
  await page.waitForURL(/\?id=\d+$/);
  assert.equal(await page.locator('input[name="revision"]').inputValue(), "1");
  await page.getByRole("button", {name:"Run preview"}).click();
  await page.waitForSelector("#preview-title");
  const importedColumns = await page.locator(".studio-table thead th").allTextContents();
  assert.deepEqual(importedColumns, oldBlocks.columns);
  const importedRows = await page.locator(".studio-table tbody tr").evaluateAll(rows =>
    rows.map(row => Array.from(row.cells, cell => Number(cell.textContent))));
  const importedDownload = page.waitForEvent("download");
  await page.locator('button[value="json"]').click();
  const importedPreview = JSON.parse(await readFile(await (await importedDownload).path(), "utf8"));
  assert.deepEqual(importedPreview.columns, importedColumns);
  assert.deepEqual(importedPreview.rows, importedRows);
  await page.goto(historyUrl);
  await page.getByRole("link", {name:"Edit from this revision"}).click();
  await page.waitForURL(/revision=1&edit=true$/);
  const stale = await context.newPage();
  await stale.goto(page.url());
  const reportId = await page.locator('#report-editor [name="id"]').inputValue();
  assert.equal(await page.locator('#report-editor [name="revision"]').inputValue(), "2");
  assert.equal(await page.locator('input[name="name"]').inputValue(), title);
  assert.deepEqual(JSON.parse(await definition.inputValue()), oldBlocks);
  await page.getByRole("button", {name:"Run preview"}).click();
  await page.waitForSelector("#preview-title");
  assert.ok(await page.getByText("Editing from revision", {exact:false}).isVisible());
  await page.locator('button[value="save"]').click();
  await page.waitForURL(base + "/equipe/relatorios/estudio?id=" + reportId);
  assert.equal(await page.locator('#report-editor [name="revision"]').inputValue(), "3");
  assert.deepEqual(JSON.parse(await definition.inputValue()), oldBlocks);
  const conflict = stale.waitForResponse(r => r.request().method() === "POST" && r.url().endsWith("/estudio"));
  await stale.locator('button[value="save"]').click();
  assert.equal((await conflict).status(), 409);
  await page.bringToFront();
  await page.getByRole("link", {name:"Revision history"}).click();
  assert.equal(await page.getByRole("link", {name:"Edit from this revision"}).count(), 0);
  await page.getByRole("link", {name:"2",exact:true}).click();
  await page.waitForURL(/\?revision=2$/);
  assert.equal(await page.locator("main pre code").textContent(), savedSql);
  await page.goto(base + "/equipe/relatorios?relatorio=acervo");
  await page.locator(".report-chart summary").first().click();
  const bars = page.locator(".report-chart meter");
  assert.ok(await bars.count() > 0);
  assert.ok(await bars.first().getAttribute("value"));
  await page.locator(".report-chart").first().scrollIntoViewIfNeeded();
  await shot("collection-chart");
  // Count each selected column independently, without changing row filters.
  await page.goto(base + "/equipe/relatorios/estudio");
  const output = page.getByRole("combobox", {name:"Preview output"});
  const originalRows = JSON.parse(await definition.inputValue());
  assert.equal(await output.inputValue(), "");
  await output.press("ArrowDown");
  assert.equal((await definition.evaluate(el => JSON.parse(el.value))).count, "present");
  await output.press("End");
  assert.equal(await output.inputValue(), "distinct");
  assert.ok(await output.evaluate(el => el === document.activeElement));
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await output.inputValue(), "present");
  await page.locator("#studio-redo").press("Enter");
  const summary = {...originalRows, count:"distinct"};
  assert.deepEqual(JSON.parse(await definition.inputValue()), summary);
  assert.ok(await page.locator("#studio-detail-actions").isHidden());
  await page.locator('button[value="to_sql"]').press("Enter");
  const headers = summary.columns.map(field => "COUNT(DISTINCT " + field + ")");
  assert.equal(await page.locator("#studio-sql").inputValue(),
    "SELECT " + headers.join(", ") + "\nFROM inventory_v1\nWHERE withdrawn = :value");
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), summary);
  await page.locator('input[name="name"]').fill(title + " counts");
  await page.locator('button[value="save"]').press("Enter");
  await page.waitForURL(/\?id=\d+$/);
  const savedSummary = await page.request.get(page.url());
  assert.match(await savedSummary.text(), /<noscript><strong>Count distinct values<\/strong>/);
  assert.equal(await output.inputValue(), "distinct");
  await page.locator('button[value="html"]').press("Enter");
  await page.waitForSelector("#preview-title");
  assert.deepEqual(await page.locator(".studio-table thead th").allTextContents(), headers);
  const counts = (await page.locator(".studio-table tbody td").allTextContents()).map(Number);
  const studio = base + "/equipe/relatorios/estudio";
  const summaryForm = {csrf:await page.locator('#report-editor input[name="csrf"]').inputValue(),
    mode:"blocks", definition:JSON.stringify(summary), value:await page.locator('#report-editor [name="value"]').inputValue()};
  const preview = await page.request.post(studio, {form:{...summaryForm,format:"json"}});
  assert.deepEqual((await preview.json()).rows, [counts]);
  for (const format of ["browse","count","full_csv","full_tsv","full_json"]) {
    const refusal = await page.request.post(studio, {form:{...summaryForm,format}});
    assert.equal(refusal.status(), 422);
    assert.match(await refusal.text(), /Calculate across the full collection for all matching rows/);
  }
  await output.press("Home");
  assert.deepEqual(JSON.parse(await definition.inputValue()), originalRows);
  assert.ok(await page.locator("#studio-detail-actions").isVisible());
  // A grouping key is independent of the counted columns and survives SQL and save.
  const grouping = page.getByRole("combobox", {name:"Group by", exact:true});
  assert.ok(await page.locator("#studio-group-controls").isHidden());
  await output.press("End");
  assert.deepEqual(await grouping.locator("option").evaluateAll(options => options.map(o => o.value)), ["", ...v1Fields]);
  for (let i = 0; i < 3; ++i) await grouping.press("ArrowDown");
  assert.equal(await grouping.inputValue(), "home_branch_id");
  assert.ok(await grouping.evaluate(el => el === document.activeElement));
  const grouped = {...summary, group_by:"home_branch_id"};
  assert.deepEqual(JSON.parse(await definition.inputValue()), grouped);
  await output.press("Home");
  assert.deepEqual(JSON.parse(await definition.inputValue()), originalRows);
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await grouping.inputValue(), grouped.group_by);
  await page.locator('button[value="to_sql"]').press("Enter");
  const groupedSql = "SELECT home_branch_id, " + headers.join(", ") +
    "\nFROM inventory_v1\nWHERE withdrawn = :value\nGROUP BY home_branch_id\nORDER BY home_branch_id";
  const draft = page.locator("#studio-sql");
  assert.equal(await draft.inputValue(), groupedSql);
  const wrongOrder = groupedSql.replace("ORDER BY home_branch_id", "ORDER BY item_id");
  await draft.fill(wrongOrder);
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.match(await page.getByRole("alert").innerText(), /same fields in the same order in GROUP BY and ORDER BY/);
  assert.equal(await draft.inputValue(), wrongOrder);
  assert.deepEqual(JSON.parse(await definition.inputValue()), grouped);
  await draft.fill(groupedSql);
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.equal(await grouping.inputValue(), grouped.group_by);
  await page.locator('button[value="save"]').press("Enter");
  await page.waitForURL(/\?id=\d+$/);
  assert.deepEqual(JSON.parse(await definition.inputValue()), grouped);
  await page.locator('button[value="html"]').press("Enter");
  await page.waitForSelector("#preview-title");
  assert.deepEqual(await page.locator(".studio-table thead th").allTextContents(), [grouped.group_by, ...headers]);
  const groupedPreview = await page.request.post(studio, {form:{...summaryForm,format:"json",definition:JSON.stringify(grouped)}});
  const groupedRows = (await groupedPreview.json()).rows;
  assert.deepEqual(await summaryCells(), labeledRows(groupedRows));
  assert.ok(await page.locator("#studio-detail-actions").isHidden());
  // Each key is unique. Focus follows a key when the order changes.
  const second = page.locator("#studio-group-by-1");
  assert.equal(await second.locator('option[value="home_branch_id"]').count(), 0);
  await second.press("End");
  const pair = {...summary, group_by:["home_branch_id","withdrawn"]};
  assert.deepEqual(JSON.parse(await definition.inputValue()), pair);
  assert.ok(await second.evaluate(el => el === document.activeElement));
  await page.getByRole("button", {name:/Move up · Group by · Withdrawn/}).press("Enter");
  assert.equal(await grouping.inputValue(), "withdrawn");
  assert.ok(await grouping.evaluate(el => el === document.activeElement));
  await page.getByRole("button", {name:/Remove · Group by · Withdrawn/}).press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), grouped);
  await page.locator("#studio-undo").press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()).group_by, [...pair.group_by].reverse());
  await page.locator("#studio-undo").press("Enter");
  await output.press("Home");
  assert.deepEqual(JSON.parse(await definition.inputValue()), originalRows);
  await page.locator("#studio-undo").press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), pair);
  await page.locator('button[value="to_sql"]').press("Enter");
  assert.equal(await draft.inputValue(), "SELECT home_branch_id, withdrawn, " + headers.join(", ") +
    "\nFROM inventory_v1\nWHERE withdrawn = :value\nGROUP BY home_branch_id, withdrawn\nORDER BY home_branch_id, withdrawn");
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), pair);
  await page.locator('button[value="save"]').press("Enter");
  await page.waitForURL(/\?id=\d+$/);
  assert.deepEqual(JSON.parse(await definition.inputValue()), pair);
  await page.locator('button[value="html"]').press("Enter");
  await page.waitForSelector("#preview-title");
  assert.deepEqual(await page.locator(".studio-table thead th").allTextContents(), [...pair.group_by, ...headers]);
  const pairPreview = await page.request.post(studio, {form:{...summaryForm,format:"json",definition:JSON.stringify(pair)}});
  const pairRows = (await pairPreview.json()).rows;
  assert.deepEqual(pairRows, groupedRows.map(([branch,...values]) => [branch, Number(summaryForm.value), ...values]));
  const withdrawalRows = rows => labeledRows(rows).map(([branch,flag,...values]) =>
    [branch, flag + " · " + (flag === "0" ? "Not withdrawn" : "Withdrawn"), ...values]);
  assert.deepEqual(await summaryCells(), withdrawalRows(pairRows));
  // Reconcile snapshot counts with the full detail download, independent of preview limits.
  const detailResponse = await page.request.post(studio, {form:{...summaryForm, format:"full_json",
    definition:JSON.stringify({...originalRows,columns:v1Fields})}});
  const matching = (await detailResponse.json()).rows;
  const branches = [...new Set(matching.map(row => row[2]))].sort((a,b) => a-b);
  const totals = branches.map(branch => {
    const rows = matching.filter(row => row[2] === branch);
    return [branch, Number(summaryForm.value), ...summary.columns.map(field =>
      new Set(rows.map(row => row[v1Fields.indexOf(field)]).filter(value => value !== null)).size)];
  });
  await page.getByRole("button", {name:"Calculate across the full collection"}).press("Enter");
  await page.getByRole("heading", {name:"Full collection summary"}).waitFor();
  assert.deepEqual(await summaryCells(), withdrawalRows(totals));
  assert.deepEqual(JSON.parse(await definition.inputValue()), pair);
  const summaryColumns = [...pair.group_by, ...headers];
  for (const extension of ["csv","tsv","json"]) {
    const pending = page.waitForEvent("download");
    await page.locator('button[value="summary_' + extension + '"]').press("Enter");
    const attachment = await pending;
    assert.equal(attachment.suggestedFilename(), "inventory_v1-full-summary." + extension);
    const body = await readFile(await attachment.path(), "utf8");
    if (extension === "json") {
      assert.deepEqual(JSON.parse(body), {version:1,scope:"full_summary",source:"inventory_v1",
        matched:matching.length,columns:summaryColumns,rows:totals});
    } else {
      const separator = extension === "tsv" ? "\t" : ",";
      assert.equal(body, [summaryColumns, ...totals].map(row => row.join(separator) + "\r\n").join(""));
    }
  }
  const withOptions = await page.request.post(studio, {form:{...summaryForm,format:"summary_csv",
    definition:JSON.stringify(pair),csv_semicolon:true,csv_bom:true}});
  assert.equal(withOptions.headers()["cache-control"],"no-store");
  assert.equal((await withOptions.body()).toString(), "\ufeff" +
    [summaryColumns, ...totals].map(row => row.join(";") + "\r\n").join(""));
  await output.press("Home");
  assert.ok(await page.locator("#studio-summary").isHidden());
  const noMeasure = await page.request.post(studio, {form:{...summaryForm,format:"summary",definition:JSON.stringify(originalRows)}});
  assert.equal(noMeasure.status(),422);
  const invalidDownload = await page.request.post(studio, {form:{...summaryForm,format:"summary_json",definition:JSON.stringify(originalRows)}});
  assert.equal(invalidDownload.status(),422);
  assert.equal(invalidDownload.headers()["content-disposition"],undefined);
  assert.equal(await output.locator("[data-measure]").count(), 0);
  await page.goto(studio + "/modelo?template=hub_holdings");
  const hubFields = ["work_count", "instance_count", "item_count", "withdrawn_count"];
  await output.selectOption("sum");
  const hubSummary = JSON.parse(await definition.inputValue());
  assert.deepEqual(hubSummary.columns, hubFields);
  await page.locator('button[value="to_sql"]').press("Enter");
  assert.match(await draft.inputValue(), /SUM\(work_count\).*\sFROM hub_holdings_v1/);
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), hubSummary);
  await page.goto(studio + "/modelo?template=instance_holdings");
  const holdings = JSON.parse(await definition.inputValue());
  const holdingsForm = {csrf:await page.locator('#report-editor input[name="csrf"]').inputValue(),
    mode:"blocks", definition:JSON.stringify(holdings)};
  const holdingRows = await (await page.request.post(studio, {form:{...holdingsForm,format:"full_json"}})).json();
  const quantities = ["item_count","withdrawn_count"];
  await output.press("End");
  assert.equal(await output.inputValue(), "max");
  assert.deepEqual(JSON.parse(await definition.inputValue()).columns, quantities);
  await page.locator("#studio-undo").press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), holdings);
  for (const op of ["sum","avg","min","max"]) {
    await output.selectOption(op);
    const blocks = JSON.parse(await definition.inputValue());
    assert.deepEqual(blocks.columns, quantities);
    assert.equal(await page.locator("#column-work_id").count(), 0);
    const response = await page.request.post(studio, {form:{...holdingsForm,format:"summary_json",definition:JSON.stringify(blocks)}});
    const expected = quantities.map(field => {
      const values = holdingRows.rows.map(row => row[holdingRows.columns.indexOf(field)]);
      if (!values.length) return null;
      const sum = values.reduce((a,b) => a+b,0);
      return {sum,avg:sum/values.length,min:Math.min(...values),max:Math.max(...values)}[op];
    });
    assert.deepEqual((await response.json()).rows,[expected]);
  }
  await output.selectOption("avg");
  await grouping.selectOption("work_id");
  const byWork = JSON.parse(await definition.inputValue());
  await page.locator('button[value="to_sql"]').press("Enter");
  assert.match(await draft.inputValue(), /SELECT work_id, AVG\(item_count\), AVG\(withdrawn_count\)/);
  await page.locator('button[value="to_blocks"]').press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), byWork);
  const forged = await page.request.post(studio, {form:{...holdingsForm,format:"summary_json",
    definition:JSON.stringify({...byWork,columns:["work_id"]})}});
  assert.equal(forged.status(),422);
  await page.goto(studio + "/modelo?template=work_holdings");
  const works = JSON.parse(await definition.inputValue());
  const workForm = {csrf:await page.locator('#report-editor input[name="csrf"]').inputValue(),mode:"blocks"};
  const detailWorks = await (await page.request.post(studio, {form:{...workForm,format:"full_json",
    definition:JSON.stringify(works)}})).json();
  for (const field of works.columns.slice(1)) await page.locator("#column-" + field).press("Space");
  await output.selectOption("by_column");
  const measureAt = i => page.locator("#studio-measure-" + i);
  const currentChoices = await measureAt(0).locator("option").count();
  await findColumn.fill("item_count average");
  assert.equal(await measureAt(0).locator("option").count(), currentChoices);
  assert.equal(await measureAt(1).locator("option").count(), 2);
  await findColumn.press("Enter");
  assert.equal(await page.evaluate(() => document.activeElement.id), "studio-measure-1");
  await measureAt(1).selectOption("avg.item_count");
  assert.equal(await page.evaluate(() => document.activeElement.id), "studio-measure-1");
  assert.ok(await measureAt(2).isDisabled());
  await findColumn.press("Escape");
  assert.equal(await measureAt(2).locator('[value="avg.item_count"],[value="avg.work_id"]').count(), 0);
  await measureAt(2).selectOption("max.item_count");
  const mixed = {...works, columns:["work_id","item_count","item_count"],count:["present","avg","max"]};
  assert.deepEqual(JSON.parse(await definition.inputValue()), mixed);
  const lastControls = page.locator(".studio-column").filter({has:measureAt(2)}).locator("button");
  await lastControls.first().press("Enter");
  assert.equal(await measureAt(1).inputValue(), "max.item_count");
  // The remaining measure already uses the only match, so Add measure cannot take focus.
  await findColumn.fill("max.item_count");
  await lastControls.last().press("Enter");
  assert.ok(await measureAt(2).isDisabled());
  assert.ok(await findColumn.evaluate(el => el === document.activeElement));
  assert.equal(await findColumn.inputValue(), "max.item_count");
  await page.keyboard.press("Escape");
  assert.ok(await measureAt(2).isEnabled());
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await measureAt(2).inputValue(), "avg.item_count");
  await lastControls.last().press("Enter");
  assert.equal(await measureAt(2).inputValue(), "");
  assert.ok(await measureAt(2).evaluate(el => el === document.activeElement));
  for (let i = 0; i < 2; ++i) await page.locator("#studio-undo").press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), mixed);
  await page.locator('button[value="to_sql"]').press("Enter");
  assert.equal(await draft.inputValue(), "SELECT COUNT(work_id), AVG(item_count), MAX(item_count)\nFROM work_holdings_v1");
  await page.locator('button[value="to_blocks"]').press("Enter");
  await page.locator('input[name="name"]').fill("Mixed holdings");
  await page.locator('button[value="save"]').click();
  await page.waitForURL(/\?id=\d+/);
  await page.reload();
  assert.equal(await output.inputValue(), "by_column");
  assert.deepEqual(JSON.parse(await definition.inputValue()), mixed);
  const itemsPerWork = detailWorks.rows.map(row => row[detailWorks.columns.indexOf("item_count")]);
  const expectedWork = itemsPerWork.length
    ? [itemsPerWork.length,itemsPerWork.reduce((a,b) => a+b,0)/itemsPerWork.length,Math.max(...itemsPerWork)]
    : [0,null,null];
  const workSummary = await page.request.post(studio, {form:{...workForm,format:"summary_json",definition:JSON.stringify(mixed)}});
  assert.deepEqual((await workSummary.json()).rows,[expectedWork]);
  const workPreview = await page.request.post(studio, {form:{...workForm,format:"json",definition:JSON.stringify(mixed)}});
  const previewWork = await workPreview.json();
  assert.deepEqual(previewWork.columns, ["COUNT(work_id)","AVG(item_count)","MAX(item_count)"]);
  if (itemsPerWork.length <= 1000) assert.deepEqual(previewWork.rows,[expectedWork]);
  await page.locator('button[value="html"]').press("Enter");
  await page.waitForSelector("#preview-title");
  assert.equal(await outdated.textContent(), "");
  await measureAt(2).selectOption("min.item_count");
  assert.match(await outdated.textContent(), /previous run/);
  await page.locator("#studio-undo").press("Enter");
  assert.equal(await outdated.textContent(), "");
  assert.deepEqual(JSON.parse(await definition.inputValue()), mixed);
  await output.press("Home");
  assert.deepEqual(JSON.parse(await definition.inputValue()).columns, ["work_id","item_count"]);
  await newReport.click();
  await templates.click();
  await page.getByRole("link", {name:"Work holdings summary", exact:true}).press("Enter");
  assert.equal(await output.inputValue(), "by_column");
  const overview = JSON.parse(await definition.inputValue());
  assert.deepEqual(overview, {...works,
    columns:["work_id","instance_count","item_count","withdrawn_count","item_count","item_count"],
    count:["present","sum","sum","sum","avg","max"]});
  const workTotal = field => detailWorks.rows.length
    ? detailWorks.rows.reduce((sum,row) => sum + row[detailWorks.columns.indexOf(field)],0)
    : null;
  const overviewFile = page.waitForEvent("download");
  await page.locator('button[value="summary_json"]').press("Enter");
  const overviewData = JSON.parse(await readFile(await (await overviewFile).path(), "utf8"));
  assert.deepEqual(overviewData.rows, [[expectedWork[0], workTotal("instance_count"), workTotal("item_count"),
    workTotal("withdrawn_count"), expectedWork[1], expectedWork[2]]]);
  await measureAt(5).selectOption("min.item_count");
  await page.locator("#studio-undo").press("Enter");
  assert.deepEqual(JSON.parse(await definition.inputValue()), overview);
  await grouping.selectOption("has_items");
  await page.locator('button[value="summary"]').press("Enter");
  await page.getByRole("heading", {name:"Full collection summary"}).waitFor();
  const groupedFile = page.waitForEvent("download");
  await page.locator('button[value="summary_json"]').press("Enter");
  const groupedWorks = JSON.parse(await readFile(await (await groupedFile).path(), "utf8"));
  assert.deepEqual(await summaryCells(), groupedWorks.rows.map(([flag,...values]) =>
    [flag + " · " + (flag === 0 ? "Without Items" : "With Items"), ...values.map(String)]));
  await page.locator('button[value="to_sql"]').press("Enter");
  await page.locator('button[value="html"]').press("Enter");
  await page.waitForSelector("#preview-title");
  for (const [flag] of await summaryCells()) assert.match(flag, /^[01]$/);
  for (const [name, key] of [
    ["Holdings by owning branch","home_branch_id"],
    ["Holdings by holding branch","holding_branch_id"],
  ]) {
    await newReport.click();
    await templates.click();
    await page.getByRole("link", {name, exact:true}).press("Enter");
    const branchSummary = JSON.parse(await definition.inputValue());
    assert.deepEqual(branchSummary, {version:2, columns:["item_id","instance_id","work_id"],
      count:["present","distinct","distinct"], group_by:key, filter:null});
    assert.equal(await grouping.inputValue(), key);
    await page.locator('button[value="to_sql"]').press("Enter");
    assert.equal(await draft.inputValue(), "SELECT " + key +
      ", COUNT(item_id), COUNT(DISTINCT instance_id), COUNT(DISTINCT work_id)\nFROM inventory_v2\nGROUP BY " +
      key + "\nORDER BY " + key);
    // Even with a matching inactive block draft, SQL results stay numeric.
    await page.locator('button[value="html"]').press("Enter");
    await page.waitForSelector("#preview-title");
    for (const [id] of await summaryCells()) assert.match(id, /^\d+$/);
    await page.locator('button[value="to_blocks"]').press("Enter");
    assert.deepEqual(JSON.parse(await definition.inputValue()), branchSummary);
    const branchDetail = {version:2,columns:[key,"instance_id","work_id"],filter:null};
    const detail = await page.request.post(studio, {form:{...workForm,format:"full_json",definition:JSON.stringify(branchDetail)}});
    const rows = (await detail.json()).rows;
    const ids = [...new Set(rows.map(row => row[0]))].sort((a,b) => a-b);
    const expected = ids.map(id => {
      const items = rows.filter(row => row[0] === id);
      return [id, items.length, new Set(items.map(row => row[1])).size, new Set(items.map(row => row[2])).size];
    });
    await page.locator('button[value="summary"]').press("Enter");
    await page.getByRole("heading", {name:"Full collection summary"}).waitFor();
    assert.deepEqual(await summaryCells(), labeledRows(expected));
    const file = page.waitForEvent("download");
    await page.locator('button[value="summary_json"]').press("Enter");
    assert.deepEqual(JSON.parse(await readFile(await (await file).path(), "utf8")).rows, expected);
    if (key === "home_branch_id") {
      await second.selectOption("holding_branch_id");
      await page.locator('button[value="html"]').press("Enter");
      await page.getByRole("heading", {name:"Full collection summary"}).waitFor({state:"detached"});
      await page.waitForSelector("#preview-title");
      const twoKeys = await page.request.post(studio, {form:{...workForm,format:"json",definition:await definition.inputValue()}});
      const both = (await twoKeys.json()).rows;
      assert.deepEqual(await summaryCells(), both.map(([home,holding,...values]) => [
        home + " · " + branchNames.get(home), holding + " · " + branchNames.get(holding), ...values.map(String),
      ]));
    }
  }
  // The same numeric code has a different label in each catalog vocabulary.
  for (const [template,field,labels] of [
    ["agents","agent_kind",["person","organization","meeting","family"]],
    ["subjects","subject_kind",["topic","place","person","title","genre/form","period","organization","meeting","family"]],
    ["instance_identifiers","identifier_kind",["ISBN","ISSN","LCCN","EAN","control number","DOI","ISMN","OCLC number"]],
    ["work_relations","relation_kind",["translation of","adaptation of","part of","supplement to","continuation of"]],
  ]) {
    await page.goto(studio + "/modelo?template=" + template);
    await output.selectOption("present");
    await grouping.selectOption(field);
    for (const [screen,format] of [["html","json"],["summary","summary_json"]]) {
      await page.locator('button[value="' + screen + '"]').press("Enter");
      await page.waitForSelector("#preview-title");
      const file = page.waitForEvent("download");
      await page.locator('button[value="' + format + '"]').press("Enter");
      const data = JSON.parse(await readFile(await (await file).path(), "utf8"));
      assert.equal(data.columns[0], field);
      assert.deepEqual(await summaryCells(), data.rows.map(([code,...counts]) => {
        assert.equal(typeof code, "number");
        const label = labels[code - 1];
        return [label ? code + " · " + label : String(code), ...counts.map(String)];
      }));
    }
  }
  assert.deepEqual(errors, []);
  console.log("report studio: keyboard and drag composition, undo/redo, private save, reopen, SQL, preview, download passed");
} finally {
  await browser.close();
}
