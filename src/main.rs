use chrono::{DateTime, Local, TimeDelta};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use uuid::Uuid;

const TASK_FILE: &str = "~/Documents/tasks.yaml";

#[derive(Serialize, Deserialize, Debug, Clone)]
struct Task {
    id: Uuid,
    name: String,
    description: String,
    requires: Vec<Uuid>,
    category: Option<String>,
    done: bool,
    due: Option<DateTime<Local>>,
}

#[derive(Parser)]
#[command(name = "task", about = "A terminal task manager")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Add a new task
    Add {
        name: String,
        description: Option<String>,
        #[arg(short, long)]
        due: Option<String>,
        #[arg(short, long)]
        category: Option<String>,
        #[arg(short, long)]
        edit: bool,
    },
    /// Mark a task as done
    Done { name: String },
    /// Reopen a completed task
    Reopen { name: String },
    /// Rename a task
    Rename { name: String, new_name: String },
    /// Append info to a task description
    Info {
        name: String,
        description: String,
        #[arg(short, long)]
        reset: bool,
    },
    /// Add a requirement to a task
    Require { name: String, dependency: String },
    /// Remove a requirement from a task
    Unrequire { name: String, dependency: String },
    /// Set the category of a task
    Category { name: String, cat: String },
    /// Delete a task
    Delete { name: String },
    /// Edit a task description in your editor
    Edit { name: String },
    /// Generate and display a dependency graph
    Graph {
        #[arg(short, long)]
        category: Option<String>,
        #[arg(short, long)]
        source: bool,
        #[arg(short, long)]
        monochrome: bool,
    },
    /// List all tasks
    List,
    /// Show tasks due today
    Day,
    /// Show tasks due this week
    Week,
    /// Show details for a specific task
    Show { name: String },
}

fn get_task_file() -> PathBuf {
    PathBuf::from(shellexpand::tilde(TASK_FILE).into_owned())
}

fn load_tasks() -> Vec<Task> {
    let path = get_task_file();
    if !path.exists() {
        return Vec::new();
    }
    let file = fs::File::open(path).expect("Failed to open task file");
    serde_yaml::from_reader(file).unwrap_or_else(|_| Vec::new())
}

fn save_tasks(tasks: &[Task]) {
    let path = get_task_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("Failed to create directories");
    }
    let file = fs::File::create(path).expect("Failed to create task file");
    serde_yaml::to_writer(file, tasks).expect("Failed to write yaml");
}

fn resolve_task_idx(tasks: &[Task], name_or_index: &str) -> Option<usize> {
    if let Ok(idx) = name_or_index.parse::<usize>() {
        if idx < tasks.len() {
            return Some(idx);
        }
    }
    tasks.iter().position(|t| t.name == name_or_index)
}

fn edit_in_editor(initial_content: &str) -> String {
    let mut file = tempfile::Builder::new()
        .suffix(".markdown")
        .tempfile()
        .expect("Failed to create temp file");

    write!(file, "{}", initial_content).unwrap();

    let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vim".to_string());
    Command::new(editor)
        .arg(file.path())
        .status()
        .expect("Failed to open editor");

    let mut content = String::new();
    let mut f = OpenOptions::new().read(true).open(file.path()).unwrap();
    f.read_to_string(&mut content).unwrap();
    content.trim().to_string()
}

fn main() {
    let cli = Cli::parse();
    let mut tasks = load_tasks();

    match cli.command {
        Commands::Add {
            name,
            description,
            due,
            category,
            edit,
        } => {
            if tasks.iter().any(|t| t.name == name) {
                println!("Warning: task already exists");
                return;
            }

            let mut desc = description.unwrap_or_default();
            if edit {
                desc = edit_in_editor(&desc);
            }

            // Note: Rust Chrono doesn't have a built-in "human" parser like nushell.
            // We expect standard formats like RFC3339 for this translation.
            let parsed_due = due.map(|d| {
                DateTime::parse_from_rfc3339(&d)
                    .unwrap()
                    .with_timezone(&Local)
            });

            let task = Task {
                id: Uuid::new_v4(),
                name,
                description: desc,
                requires: vec![],
                category,
                done: false,
                due: parsed_due,
            };

            tasks.push(task.clone());
            save_tasks(&tasks);
            println!("Added task #{}", tasks.len() - 1);
        }
        Commands::Done { name } => {
            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                tasks[idx].done = true;
                save_tasks(&tasks);
                println!("Marked '{}' as done.", tasks[idx].name);
            }
        }
        Commands::Reopen { name } => {
            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                tasks[idx].done = false;
                save_tasks(&tasks);
                println!("Reopened '{}'.", tasks[idx].name);
            }
        }
        Commands::Rename { name, new_name } => {
            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                tasks[idx].name = new_name;
                save_tasks(&tasks);
            }
        }
        Commands::Info {
            name,
            description,
            reset,
        } => {
            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                if reset {
                    tasks[idx].description = description;
                } else {
                    tasks[idx].description = format!("{}\n{}", tasks[idx].description, description)
                        .trim()
                        .to_string();
                }
                save_tasks(&tasks);
            }
        }
        Commands::Require { name, dependency } => {
            let dep_id = if let Some(idx) = resolve_task_idx(&tasks, &dependency) {
                tasks[idx].id
            } else {
                let new_dep = Task {
                    id: Uuid::new_v4(),
                    name: dependency.clone(),
                    description: String::new(),
                    requires: vec![],
                    category: None,
                    done: false,
                    due: None,
                };
                let id = new_dep.id;
                tasks.push(new_dep);
                id
            };

            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                if !tasks[idx].requires.contains(&dep_id) {
                    tasks[idx].requires.push(dep_id);
                }
                save_tasks(&tasks);
            }
        }
        Commands::Unrequire { name, dependency } => {
            if let Some(dep_idx) = resolve_task_idx(&tasks, &dependency) {
                let dep_id = tasks[dep_idx].id;
                if let Some(idx) = resolve_task_idx(&tasks, &name) {
                    tasks[idx].requires.retain(|&id| id != dep_id);
                    save_tasks(&tasks);
                }
            }
        }
        Commands::Category { name, cat } => {
            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                tasks[idx].category = Some(cat);
                save_tasks(&tasks);
            }
        }
        Commands::Delete { name } => {
            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                let id_to_remove = tasks[idx].id;
                tasks.remove(idx);
                for task in &mut tasks {
                    task.requires.retain(|&req_id| req_id != id_to_remove);
                }
                save_tasks(&tasks);
                println!("Deleted task.");
            }
        }
        Commands::Edit { name } => {
            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                let new_desc = edit_in_editor(&tasks[idx].description);
                tasks[idx].description = new_desc;
                save_tasks(&tasks);
            }
        }
        Commands::List => {
            for (i, task) in tasks.iter().enumerate() {
                let status = if task.done { "[x]" } else { "[ ]" };
                println!("{} {} {}", status, i, task.name);
            }
        }
        Commands::Day => {
            let tomorrow = Local::now() + TimeDelta::try_days(1).unwrap();
            let mut filtered: Vec<_> = tasks
                .iter()
                .filter(|t| !t.done && t.due.is_some() && t.due.unwrap() < tomorrow)
                .collect();
            filtered.sort_by_key(|t| t.due.unwrap());
            for task in filtered {
                println!(
                    "{} - Due: {}",
                    task.name,
                    task.due.unwrap().format("%Y-%m-%d %H:%M")
                );
            }
        }
        Commands::Week => {
            let next_week = Local::now() + TimeDelta::try_days(7).unwrap();
            let mut filtered: Vec<_> = tasks
                .iter()
                .filter(|t| !t.done && t.due.is_some() && t.due.unwrap() < next_week)
                .collect();
            filtered.sort_by_key(|t| t.due.unwrap());
            for task in filtered {
                println!(
                    "{} - Due: {}",
                    task.name,
                    task.due.unwrap().format("%Y-%m-%d %H:%M")
                );
            }
        }
        Commands::Show { name } => {
            if let Some(idx) = resolve_task_idx(&tasks, &name) {
                let yaml = serde_yaml::to_string(&tasks[idx]).unwrap();
                println!("{}", yaml);
            }
        }
        Commands::Graph {
            category,
            source,
            monochrome,
        } => {
            let (bg, fg, done_color) = if monochrome {
                ("white", "black", "darkgreen")
            } else {
                ("transparent", "#cccccc", "palegreen")
            };

            let mut lines = vec![
                "digraph {".to_string(),
                "graph [".to_string(),
                "  rankdir = \"LR\"".to_string(),
                "  layout = \"dot\"".to_string(),
                "  newrank = true".to_string(),
                "  concentrate = true".to_string(),
                format!("  bgcolor = \"{}\"", bg),
                "]".to_string(),
                format!("edge [ color = \"{}\" fontcolor = \"{}\" ]", fg, fg),
                format!("node [ color = \"{}\" fontcolor = \"{}\" ]", fg, fg),
            ];

            let display_tasks: Vec<_> = tasks
                .iter()
                .enumerate()
                .filter(|(_, t)| category.is_none() || t.category.as_ref() == category.as_ref())
                .collect();

            // Subgraphs
            let mut subgraphs: HashMap<String, Vec<Uuid>> = HashMap::new();
            for (_, task) in &display_tasks {
                if let Some(cat) = &task.category {
                    subgraphs.entry(cat.clone()).or_default().push(task.id);
                }
            }

            for (cat, members) in subgraphs {
                lines.push(format!("subgraph cluster_{} {{", cat.replace(" ", "_")));
                lines.push(format!("label = \"{}\"", cat));
                lines.push(format!("color = \"{}\"", fg));
                lines.push(format!("fontcolor = \"{}\"", fg));
                for m in members {
                    lines.push(format!("\"{}\"", m));
                }
                lines.push("}".to_string());
            }

            // Nodes & Edges
            for (idx, task) in &display_tasks {
                let checkbox = if task.done { "☑" } else { "☐" };
                let color = if task.done { done_color } else { fg };

                let desc = task
                    .description
                    .trim()
                    .replace("\n", "\\l")
                    .replace("\"", "\\\"")
                    .replace("( )", "☐")
                    .replace("(/)", "☑");

                let mut label = format!("{} #{}: {}|{}", checkbox, idx, task.name, desc)
                    .replace("<", "\\<")
                    .replace(">", "\\>");

                if let Some(due) = task.due {
                    label = format!("{}\\l|{}", label, due.format("%Y-%m-%d"));
                }

                lines.push(format!(
                    "\"{}\" [shape = record label = \"{}\\l\" color = \"{}\" fontcolor = \"{}\"]",
                    task.id, label, color, color
                ));

                for dep in &task.requires {
                    lines.push(format!(
                        "\"{}\" -> \"{}\" [color = \"{}\"]",
                        dep, task.id, color
                    ));
                }
            }
            lines.push("}".to_string());

            let dot_script = lines.join("\n");

            if source {
                println!("{}", dot_script);
            } else {
                // Pipe to `dot -Tsvg | kitten icat --engine builtin`
                let mut dot_cmd = Command::new("dot")
                    .arg("-Tsvg")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .expect("Failed to start dot (is graphviz installed?)");

                dot_cmd
                    .stdin
                    .as_mut()
                    .unwrap()
                    .write_all(dot_script.as_bytes())
                    .unwrap();
                let dot_output = dot_cmd.wait_with_output().unwrap();

                let mut kitten_cmd = Command::new("kitten")
                    .args(["icat", "--engine", "builtin"])
                    .stdin(Stdio::piped())
                    .spawn()
                    .expect("Failed to start kitten");

                kitten_cmd
                    .stdin
                    .as_mut()
                    .unwrap()
                    .write_all(&dot_output.stdout)
                    .unwrap();
                kitten_cmd.wait().unwrap();
            }
        }
    }
}
