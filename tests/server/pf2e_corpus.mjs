// Receives the local Python projection and native source over a private pipe.
// No Foundry, network, published cache or saved Actor is involved.
import { createHash } from "node:crypto";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import { isDeepStrictEqual as same } from "node:util";
import { resolve } from "node:path";

const load = file => import(pathToFileURL(resolve(process.env.PWQ_CONNECTOR_DIR,file)));
const { createWizard } = await load("module/wizard.mjs");
const { fixture, gm, documentOf } = await load("tests/library-fixture.mjs");
const counts = {};
function count(key, n = 1) { counts[key] = (counts[key] ?? 0) + n; }

function origin(entry) {
  const {draft, publication} = entry;
  const text = new Set();
  function add(group, name, body) {
    if (!body) return;
    text.add(createHash("sha256").update(JSON.stringify([group,name,body])).digest("hex"));
  }
  add("monster", "", draft.description);
  for (const group of ["actions","passives","effects","items"]) {
    for (const row of draft[group] ?? []) add(group, row.name, row.description);
  }
  return {name:draft.name, publication, text:[...text]};
}

function dictionary(list) {
  return Object.fromEntries((list ?? []).map(t => [t.name ?? t,true]));
}

function world(npc, entry) {
  const {game} = fixture(gm);
  const {_id, name, type} = npc;
  const collection = entry.pack;
  const pack = {
    collection, documentName:"Actor", metadata:{packageName:"pf2e",packageType:"system"},
    index:new Map([[_id,{_id,name,type}]]), visible:true, testUserPermission:user => user === gm,
    getUuid:id => "Compendium." + collection + ".Actor." + id,
    async getIndex() { return this.index; },
    async getDocument(id) {
      if (id !== _id) throw new Error("Wrong NPC request");
      return documentOf(this.getUuid(id),name,2,{type, pack:collection, inCompendium:true,
        toObject:() => structuredClone(npc)});
    }
  };
  game.system = {id:"pf2e"};
  game.items = new Map();
  game.packs = new Map([[collection,pack]]);
  let sequence = 0;
  foundry.utils = {randomID:() => (++sequence).toString(36).padStart(16,"0")};
  // Simulate installed PF2e dictionaries for this creature only.
  const d = entry.draft;
  globalThis.CONFIG = {PF2E:{
    creatureTraits:dictionary(d.traits), languages:dictionary(d.languages),
    skills:dictionary(d.skills), senses:dictionary(d.senses), immunityTypes:dictionary(d.immunities),
    resistanceTypes:dictionary(d.resistances), weaknessTypes:dictionary(d.weaknesses),
    npcAttackTraits:dictionary([d,...(d.attacks ?? [])].flatMap(a => a.attack_traits ?? []))
  }};
}

// PF2e permits either one selector/type or a singleton list on these keys.
function normalizedRules(rules) {
  return rules?.map(rule => {
    const key = ["DamageDice","FlatModifier"].includes(rule.key) ? "selector" :
      ["Resistance","Weakness"].includes(rule.key) ? "type" : null;
    if (!key || !Array.isArray(rule[key]) || rule[key].length !== 1) return rule;
    return {...rule, [key]:rule[key][0]};
  });
}

function compareItems(npc, draft, actor) {
  function verify(key, equivalent) {
    count("checked_" + key);
    if (!equivalent) count("lost_" + key);
  }
  // Compare selected components within the same family. Some source abilities
  // share their name with gear, strikes or other copies at different ranks.
  const family = item => {
    if (item.type === "action") return item.system.actionType?.value === "passive" ? "passives" : "actions";
    if (item.type === "effect") return "effects";
    if (item.type === "melee") return "attacks";
    if (["spell","spellcastingEntry","lore","condition"].includes(item.type)) return item.type;
    return "items";
  };
  for (const group of ["actions","passives","attacks","items","effects"]) {
    const parts = [...(draft[group] ?? [])];
    if (group === "attacks" && draft.strike) parts.unshift({name:draft.strike});
    const before = npc.items.filter(i => family(i) === group);
    const after = actor.items.filter(i => family(i) === group);
    for (const name of new Set(parts.map(p => p.name))) {
      const rows = parts.filter(p => p.name === name);
      let source = before.filter(i => i.name === name);
      const exported = after.filter(i => i.name === name);
      verify("selection", exported.length === rows.length);
      // Several strikes can share a name, even if only one had valid damage.
      if (source.length !== rows.length && group === "attacks") {
        const selected = source.filter(i => exported.some(r => r.system.bonus.value === i.system.bonus?.value));
        if (selected.length === exported.length) source = selected;
      }
      if (source.length !== rows.length) {
        count("ambiguous_component", rows.length);
        continue;
      }
      for (const [i,row] of rows.entries()) {
        const raw = source[i], restored = exported[i];
        if (!restored) continue;
        const x = raw.system, y = restored.system;
        verify("type", raw.type === restored.type);
        if (raw.img) verify("icon", raw.img === restored.img);
        if (raw._stats?.compendiumSource) verify("item_origin",raw._stats.compendiumSource === restored._stats?.compendiumSource);
        if (x.rules?.length) verify("rules",same(normalizedRules(x.rules),normalizedRules(y.rules)));
        if (x.category) verify("category", x.category === y.category);
        if (x.deathNote) verify("death_note", y.deathNote === true);
        if (x.equipped) verify("equipped",same(x.equipped,y.equipped));
        if (x.spell?.system) verify("scroll_spell",x.spell.name === y.spell?.name);
        if (x.attackEffects?.value?.length) verify("strike_effects",same(x.attackEffects.value,y.attackEffects?.value));
        if (x.traits?.value?.length && group !== "attacks") verify("traits",same(x.traits.value,y.traits?.value));
        if (x.description?.value && row.description && row.description !== "Synthetic text.") {
          verify("rich_text",x.description.value === y.description?.value);
        }
      }
    }
  }
  const sourceSpells = npc.items.filter(i => i.type === "spell");
  const targetSpells = actor.items.filter(i => i.type === "spell");
  const byId = new Map(targetSpells.map(i => [i._id,i]));
  for (const row of draft.spellcasting ?? []) {
    if (row.mode === "ritual") continue;
    const entry = i => i.type === "spellcastingEntry" && i.name === row.name &&
      i.system.prepared?.value === row.mode && i.system.tradition?.value === row.tradition;
    const source = npc.items.filter(entry);
    const target = actor.items.filter(entry);
    if (source.length !== 1 || target.length !== 1) {
      count("ambiguous_caster");
      continue;
    }
    const [a] = source, [b] = target;
    if (a.system.proficiency) verify("casting_proficiency",same(a.system.proficiency,b.system.proficiency));
    const spells = sourceSpells.filter(i => i.system.location?.value === a._id);
    const result = targetSpells.filter(i => i.system.location?.value === b._id);
    for (const name of new Set((row.spells ?? []).map(s => s.name))) {
      const selected = spells.filter(i => i.name === name);
      const actual = result.filter(i => i.name === name);
      verify("spell_presence", actual.length > 0);
      // Match duplicate names as a multiset of snapshots. One item may be
      // prepared at multiple ranks, so never assume one document per rank.
      verify("spell_count",selected.length === actual.length);
      for (const {system:y} of actual) {
        const index = selected.findIndex(({system:x}) =>
          x.description?.value === y.description?.value && same(x.heightening,y.heightening));
        verify("spell_text_and_heightening",index >= 0);
        if (index >= 0) selected.splice(index,1);
      }
    }
    if (row.mode !== "prepared") continue;
    for (const [rank,slot] of Object.entries(a.system.slots ?? {})) {
      const original = (slot.prepared ?? []).filter(p => p.id).map(p => spells.find(i => i._id === p.id)?.name);
      if (!original.length || original.includes(undefined)) continue;
      const current = b.system.slots?.[rank]?.prepared ?? [];
      if (original.every(name => row.spells?.some(s => s.name === name))) {
        verify("prepared_order",same(original,current.map(p => byId.get(p.id)?.name)));
      }
    }
  }
}

function inspect(npc, draft, actor) {
  compareItems(npc,draft,actor);
  const s = npc.system, t = actor.system;
  function check(key, value) { if (!value) count("lost_" + key); }
  check("stats", t.attributes.ac.value === draft.ac && t.attributes.hp.max === draft.hp &&
    t.details.level.value === draft.level && t.perception.mod === draft.perception);
  check("abilities", Object.entries(s.abilities ?? {}).every(([k,v]) => v.mod === t.abilities?.[k]?.mod));
  check("rarity", s.traits?.rarity === t.traits?.rarity);
  check("size", s.traits?.size?.value === t.traits?.size?.value);
  check("publication", ["title","license","remaster"].every(k =>
    s.details.publication[k] === t.details.publication?.[k]));
  check("resources", ["focus","mythicPoints"].every(k => ["value","max"].every(field =>
    s.resources?.[k]?.[field] === undefined
      ? t.resources?.[k]?.[field] === undefined
      : Number(s.resources[k][field]) === t.resources?.[k]?.[field])));
  if (s.details.publicNotes && draft.description) {
    count("checked_public_notes");
    check("public_notes", t.details.publicNotes === s.details.publicNotes);
  }
  check("portrait", !npc.img || npc.img === actor.img);
  check("token", ["displayName","displayBars","lockRotation"].every(k =>
    npc.prototypeToken?.[k] === actor.prototypeToken?.[k]));
  check("hp_notes", !s.attributes.hp.details || t.attributes.hp.details === s.attributes.hp.details);
  check("save_notes", !s.attributes.allSaves?.value || t.attributes.allSaves?.value === s.attributes.allSaves.value);
  check("skills", (draft.skills ?? []).every(({name}) =>
    !s.skills[name]?.note || t.skills[name]?.note === s.skills[name].note));
}

async function run({npc, entry}) {
  const {draft} = entry;
  draft.template_origin ??= origin(entry);
  draft.name = "Synthetic export";
  // A GM must fill these in before save. Placeholder text is a new edit.
  for (const row of [draft, ...(draft.actions ?? [])]) {
    if (!row.description.trim()) {
      count(row === draft ? "manual_actor_text" : "manual_action_text");
      row.description = "Synthetic text.";
    }
  }
  if (Buffer.byteLength(JSON.stringify(draft)) > 30000) count("oversized");
  world(npc,entry);
  let actor, reviews = 0, writes = 0;
  foundry.documents.Actor = { implementation:{ async create(data) {
    if (++writes !== 1 || reviews !== 1) throw new Error("Invalid approval order");
    actor = structuredClone(data);
    return data;
  } } };
  const result = await createWizard({op:"wizard",draft}, () => true, new AbortController().signal,
    async () => { reviews++; return true; }, text => text.replaceAll("&","&amp;")
      .replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;").replaceAll("'","&#39;"));
  count(result.status);
  if (result.status === "created") inspect(npc,draft,actor);
}

for await (const line of createInterface({input:process.stdin})) {
  count("attempts");
  await run(JSON.parse(line));
}
console.log(JSON.stringify(counts));
if (!counts.created || counts.created !== counts.attempts || Object.keys(counts).some(k => k.startsWith("lost_"))) {
  process.exitCode = 1;
}
