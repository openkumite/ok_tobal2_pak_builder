use super::*;
use crate::rules::{
    fight::catalog,
    quest::{
        field::{Event, Place},
        items::Item,
    },
};
use kumite_sdk::Call;
use std::path::PathBuf;

fn menu(root: &Path) -> Result<Menu> {
    let mut menu = Menu::new(false);
    menu.roster = catalog(root)?;
    menu.adventure = Adventure::open(root);
    Ok(menu)
}
fn select(root: &Path, menu: &Menu, rule: Rule) -> Result<Party> {
    let mut p = Party::new("");
    p.rule = rule;
    p.resume = false;
    p.row = 4;
    p.setup(root, menu, 257, 540)?;
    assert_eq!(p.phase, Phase::Select);
    p.select(root, menu, [128, 64, 2, 256])?;
    assert_eq!(p.picks[0].slot, 1);
    assert_eq!(p.picks[1].slot, 0);
    assert_eq!(p.ready, [false, false, false, true]);
    p.select(root, menu, [1; 4])?;
    Ok(p)
}
#[test]
fn invalid_multiplayer_setup_is_rejected() {
    let mut p = Party::new("");
    let menu = Menu::new(false);
    let s = Setup { rule: Rule::Free, stage: STAGES.len(), seed: 0, roster: vec![usize::MAX], progress: vec![] };
    assert!(p.start(Path::new(""), &menu, s).is_err());
    assert!(p.resume(Path::new(""), vec![]).is_err());
}
#[test]
fn three_four_and_team_limits() {
    let mut p = Party::new("");
    let m = Menu::new(false);
    let path = Path::new("");
    p.setup(path, &m, 32, 1).unwrap();
    p.setup(path, &m, 64, 1).unwrap();
    assert_eq!(p.count, 3);
    p.setup(path, &m, 16, 1).unwrap();
    p.setup(path, &m, 128, 1).unwrap();
    assert_eq!((p.rule, p.count), (Rule::Teams, 4));
}
#[test]
#[ignore = "requires OK_TOBAL2_EXPORT"]
fn tobal2_play_both_four_player_modes_on_disc() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
    let m = menu(&root)?;
    for rule in [Rule::Free, Rule::Teams] {
        let mut p = select(&root, &m, rule)?;
        assert_eq!(p.phase, Phase::Battle);
        for _ in 0..5401 {
            let g = p.battle.as_mut().context("match")?;
            let pads = std::array::from_fn(|i| g.cpu(i, crate::rules::fight::mind::Foe::usual(2)));
            p.step(&root, &m, pads, 0)?;
            if p.phase == Phase::Result {
                break;
            }
        }
        let g = p.battle.as_ref().context("result")?;
        assert_eq!(p.phase, Phase::Result);
        assert!(g.hits.iter().sum::<u16>() > 0);
        p.step(&root, &m, Default::default(), 0)?;
        p.step(&root, &m, [Pad { start: true, ..Default::default() }; 4], 0)?;
        assert_eq!(p.phase, Phase::Select);
    }
    Ok(())
}
#[test]
#[ignore = "requires OK_TOBAL2_EXPORT"]
fn tobal2_four_heroes_collect_fight_and_resume() -> Result<()> {
    let saves = std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::new()));
    kumite_sdk::set_handler(move |call| match call {
        Call::SaveWrite { name, data } => {
            saves.borrow_mut().insert(name.to_owned(), data.to_vec());
            Some(vec![])
        }
        Call::SaveRead(name) => saves.borrow().get(name).cloned(),
        _ => Some(vec![]),
    });
    let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
    let m = menu(&root)?;
    let mut p = select(&root, &m, Rule::Quest)?;
    assert_eq!(p.phase, Phase::Field);
    let idle = Default::default();
    let mut heroes: Vec<_> = p.heroes.iter().map(|m| m.progress.clone()).collect();
    heroes.iter_mut().filter_map(|h| h.quest.as_mut()).for_each(|q| q.visit(Place::Dungeon));
    p.resume(&root, heroes)?;
    assert_eq!(p.heroes[1].progress.quest.as_ref().unwrap().place, Place::Dungeon);
    let sites = p.heroes[0].adventure.field.as_ref().unwrap().sites.clone();
    let monster = sites.iter().find(|s| matches!(s.event, Event::Encounter(_))).context("encounter")?;
    p.heroes[2].progress.quest.as_mut().unwrap().pack.insert(Item::new(33));
    p.heroes[3].progress.quest.as_mut().unwrap().pos = monster.at;
    p.explore(&root, idle, [0, 0, 0, 1])?;
    assert_eq!(p.phase, Phase::Battle);
    assert_eq!(p.battle.as_ref().unwrap().players.len(), 5);
    p.battle.as_mut().unwrap().players[4].hp = 0;
    p.step(&root, &m, idle, 0)?;
    assert_eq!(p.phase, Phase::Result);
    p.finish_encounter(&root)?;
    assert_eq!(p.phase, Phase::Field);
    let data = saved(4, false).context("party checkpoint")?;
    let mut reload = Party::new("");
    reload.rule = Rule::Quest;
    reload.resume(&root, serde_json::from_slice(&data)?)?;
    for (a, b) in p.heroes.iter().zip(&reload.heroes) {
        let q = b.progress.quest.as_ref().unwrap();
        assert_eq!(q.beaten(), 1);
        assert_eq!(a.progress.quest.as_ref().unwrap().hero, q.hero);
        assert_eq!(a.progress.quest.as_ref().unwrap().pack.bag, q.pack.bag);
    }
    // One hero who falls takes the others along.
    let way = sites.iter().find(|s| s.event == Event::Stairs).context("way")?;
    p.heroes[1].progress.quest.as_mut().unwrap().pos = way.at;
    p.explore(&root, idle, [0, 1, 0, 0])?;
    let quests: Vec<_> = p.heroes.iter().map(|m| m.progress.quest.as_ref().unwrap()).collect();
    assert!(quests.iter().all(|q| q.floor == 1 && q.entry == quests[1].entry && q.drop > 0));
    let fields: Vec<_> = p.heroes.iter().map(|m| &m.adventure.field.as_ref().unwrap().cells).collect();
    assert!(fields.iter().all(|cells| *cells == fields[0]));
    assert!(m.progress.quest.is_none());
    Ok(())
}

#[test]
#[ignore = "requires OK_TOBAL2_EXPORT"]
fn a_party_meets_those_who_live_in_the_village() -> Result<()> {
    kumite_sdk::set_handler(|_| Some(vec![]));
    let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
    let mut party = Party::new("");
    party.count = 4;
    party.rule = Rule::Quest;
    for place in [Place::Lobby, Place::Temple, Place::Town] {
        let heroes = (0..4).map(|hero| {
            let mut quest = Quest::new(hero, 1);
            quest.visit(place);
            Progress { quest: Some(quest), ..Default::default() }
        });
        party.resume(&root, heroes.collect())?;
        party.explore(&root, Default::default(), [0; 4])?;
        assert_eq!(party.villager().map(|f| f.pick.slot), place.villager().map(|v| v.slot));
        // They do not stand inside each other.
        let places: Vec<_> = party.heroes.iter().map(|m| m.progress.quest.as_ref().unwrap().pos).collect();
        for (i, a) in places.iter().enumerate() {
            assert!(places[..i].iter().all(|b| (a[0] - b[0]).pow(2) + (a[1] - b[1]).pow(2) > 400 * 400), "{place:?} {places:?}");
        }
    }
    Ok(())
}

/// Four heroes in a dungeon, or somewhere else.
fn there(root: &Path, place: Place) -> Result<Party> {
    let mut party = Party::new("");
    party.rule = Rule::Quest;
    let heroes = (0..4).map(|hero| {
        let mut quest = Quest::new(hero, 1);
        quest.visit(place);
        Progress { quest: Some(quest), ..Default::default() }
    });
    party.resume(root, heroes.collect())?;
    Ok(party)
}
#[test]
#[ignore = "requires OK_TOBAL2_EXPORT"]
fn heroes_of_a_party_run_jump_and_strike_each_for_himself() -> Result<()> {
    kumite_sdk::set_handler(|_| Some(vec![]));
    let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
    let menu = menu(&root)?;
    let mut p = there(&root, Place::Town)?;
    let quest = |p: &Party, i: usize| p.heroes[i].progress.quest.clone().unwrap();
    let from = [0, 1, 2, 3].map(|i| quest(&p, i));
    let (mut rose, mut strikes) = ([false; 4], [false; 4]);
    for tick in 0..90 {
        let jump = Pad { buttons: JUMP, ..Default::default() };
        let strike = Pad { buttons: u8::from(tick % 30 == 10) * 2, ..Default::default() };
        let ways = [Pad { left: true, ..Default::default() }, Pad { right: true, ..Default::default() }];
        let pads = [ways[tick / 20 % 2], if (1..20).contains(&tick) { jump } else { Default::default() }, strike, Default::default()];
        p.step(&root, &menu, pads, 0)?;
        assert_eq!(p.phase, Phase::Field, "{}", p.note);
        for i in 0..4 {
            rose[i] |= quest(&p, i).over != Over::Ground;
            strikes[i] |= p.battle.as_ref().unwrap().players[i].hits_out();
        }
    }
    assert_eq!((rose, strikes), ([false, true, false, false], [false, false, true, false]));
    // (one who runs by pushes who stands there)
    let went = [0, 1, 2, 3].map(|i| (0..2).any(|k| (from[i].pos[k] - quest(&p, i).pos[k]).abs() > 150));
    assert!(went[0] && !went[3], "{went:?}");
    Ok(())
}
#[test]
#[ignore = "requires OK_TOBAL2_EXPORT"]
fn a_party_has_one_map_and_fights_between_walls() -> Result<()> {
    kumite_sdk::set_handler(|_| Some(vec![]));
    let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
    let menu = menu(&root)?;
    let mut p = there(&root, Place::Dungeon)?;
    p.step(&root, &menu, Default::default(), 0)?;
    let charts = |p: &Party| p.heroes.iter().map(|m| m.adventure.field.as_ref().unwrap().chart().unwrap().len()).collect::<Vec<_>>();
    let before = charts(&p);
    let sites = p.heroes[0].adventure.field.as_ref().unwrap().sites.clone();
    let stairs = sites.iter().find(|s| s.event == Event::Stairs).context("stairs")?;
    p.heroes[2].adventure.field.as_mut().unwrap().step(stairs.at);
    p.step(&root, &menu, Default::default(), 0)?;
    let after = charts(&p);
    assert!(after[0] > before[0] && after.iter().all(|n| *n == after[0]), "{before:?} {after:?}");
    let mut p = there(&root, Place::Dungeon)?;
    let monster = sites.iter().find(|s| matches!(s.event, Event::Encounter(_))).context("encounter")?;
    p.heroes[3].progress.quest.as_mut().unwrap().pos = monster.at;
    p.explore(&root, Default::default(), [0, 0, 0, 1])?;
    assert_eq!(p.phase, Phase::Battle);
    let mut spots = std::collections::BTreeSet::new();
    for tick in 0..600 {
        let way = Pad { left: tick % 120 < 60, right: tick % 120 >= 60, up: tick % 90 < 30, ..Default::default() };
        p.step(&root, &menu, [way; 4], 0)?;
        let Some(g) = p.battle.as_ref().filter(|_| p.phase == Phase::Battle) else { break };
        let a = &p.heroes[0].adventure;
        for f in &g.players {
            let at = [0, 1].map(|i| a.anchor[i] + f.pos[i].round() as i32);
            assert!(a.field.as_ref().unwrap().valid(at), "{tick}: {at:?}");
            spots.insert(at.map(|v| v / 100));
        }
    }
    assert!(spots.len() > 10);
    Ok(())
}
#[test]
#[ignore = "requires OK_TOBAL2_EXPORT"]
fn a_party_sees_the_prologue_and_movies_but_not_online() -> Result<()> {
    kumite_sdk::set_handler(|_| Some(vec![]));
    let root = PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
    let m = menu(&root)?;
    let mut p = select(&root, &m, Rule::Quest)?;
    assert_eq!(p.film(), (true, None));
    assert_eq!(p.film(), (false, None));
    for (online, film) in [(false, Some(5)), (true, None)] {
        p.heroes[2].progress.quest.as_mut().unwrap().movie = Some(5);
        p.field(&root)?;
        p.room = online.then_some(Online { host: true, connected: 4, seat: Some(0) });
        assert_eq!(p.film(), (false, film));
    }
    Ok(())
}
