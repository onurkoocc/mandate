use std::iter::Peekable;
use std::str::Chars;

enum Node {
    Set(Vec<(char, char)>),
    All(Vec<Node>),
    Any(Vec<Node>),
    Repeat(Box<Node>, u32, Option<u32>),
}

enum Step {
    Set(Vec<(char, char)>, usize),
    Split(usize, usize),
    End,
}

pub(crate) struct Pattern {
    steps: Vec<Step>,
    start: usize,
    whole: bool,
}

impl Pattern {
    pub(crate) fn new(text: &str) -> Option<Self> {
        let text = text.strip_prefix('^')?;
        let (text, whole) = match text.strip_suffix('$') {
            Some(text) => (text, true),
            None => (text, false),
        };
        let mut chars = text.chars().peekable();
        let node = either(&mut chars)?;
        if chars.next().is_some() {
            return None;
        }
        let mut pattern = Self {
            steps: vec![Step::End],
            start: 0,
            whole,
        };
        pattern.start = pattern.add(&node, 0);
        Some(pattern)
    }

    fn push(&mut self, step: Step) -> usize {
        self.steps.push(step);
        self.steps.len().saturating_sub(1)
    }

    fn add(&mut self, node: &Node, next: usize) -> usize {
        match node {
            Node::Set(set) => self.push(Step::Set(set.clone(), next)),
            Node::All(nodes) => nodes.iter().rev().fold(next, |next, n| self.add(n, next)),
            Node::Any(nodes) => {
                let starts: Vec<usize> = nodes.iter().map(|n| self.add(n, next)).collect();
                let joined = starts
                    .into_iter()
                    .reduce(|a, b| self.push(Step::Split(a, b)));
                joined.unwrap_or(next)
            }
            Node::Repeat(node, least, most) => {
                let mut start = next;
                match most {
                    Some(most) => {
                        for _ in *least..*most {
                            let inner = self.add(node, start);
                            start = self.push(Step::Split(inner, next));
                        }
                    }
                    None => {
                        start = self.push(Step::End);
                        let inner = self.add(node, start);
                        if let Some(step) = self.steps.get_mut(start) {
                            *step = Step::Split(inner, next);
                        }
                    }
                }
                for _ in 0..*least {
                    start = self.add(node, start);
                }
                start
            }
        }
    }

    pub(crate) fn fits(&self, text: &str) -> bool {
        let mut now = Vec::new();
        let mut seen = vec![0_usize; self.steps.len()];
        let mut ended = self.reach(self.start, 1, &mut seen, &mut now);
        for (at, c) in text.chars().enumerate() {
            if ended && !self.whole {
                return true;
            }
            ended = false;
            let mut next = Vec::with_capacity(now.len());
            for step in now {
                if let Some(Step::Set(set, after)) = self.steps.get(step)
                    && set.iter().any(|(from, to)| (*from..=*to).contains(&c))
                {
                    ended |= self.reach(*after, at.saturating_add(2), &mut seen, &mut next);
                }
            }
            if next.is_empty() && !ended {
                return false;
            }
            now = next;
        }
        ended
    }

    fn reach(&self, from: usize, round: usize, seen: &mut [usize], out: &mut Vec<usize>) -> bool {
        let mut open = vec![from];
        let mut ended = false;
        while let Some(at) = open.pop() {
            match seen.get_mut(at) {
                Some(mark) if *mark != round => *mark = round,
                _ => continue,
            }
            match self.steps.get(at) {
                Some(Step::Set(..)) => out.push(at),
                Some(Step::Split(a, b)) => open.extend([*a, *b]),
                Some(Step::End) => ended = true,
                None => {}
            }
        }
        ended
    }
}

type Source<'a> = Peekable<Chars<'a>>;

fn either(chars: &mut Source) -> Option<Node> {
    let mut nodes = vec![sequence(chars)?];
    while chars.next_if_eq(&'|').is_some() {
        nodes.push(sequence(chars)?);
    }
    Some(Node::Any(nodes))
}

fn sequence(chars: &mut Source) -> Option<Node> {
    let mut nodes = Vec::new();
    while let Some(c) = chars.next_if(|c| !matches!(c, '|' | ')')) {
        let node = match c {
            '(' => {
                let node = either(chars)?;
                chars.next_if_eq(&')')?;
                node
            }
            '[' => Node::Set(set(chars)?),
            '\\' => chars.next().map(|c| Node::Set(vec![(c, c)]))?,
            '^' | '$' | '.' | '*' | '+' | '?' | '{' => return None,
            c => Node::Set(vec![(c, c)]),
        };
        let (least, most) = match chars.peek() {
            Some('?') => (0, Some(1)),
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('{') => {
                let counts: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                let (least, most) = counts.split_once(',').unwrap_or((&counts, &counts));
                let range = (least.parse().ok()?, Some(most.parse().ok()?));
                nodes.push(Node::Repeat(Box::new(node), range.0, range.1));
                continue;
            }
            _ => {
                nodes.push(node);
                continue;
            }
        };
        chars.next();
        nodes.push(Node::Repeat(Box::new(node), least, most));
    }
    Some(Node::All(nodes))
}

fn set(chars: &mut Source) -> Option<Vec<(char, char)>> {
    let mut set = Vec::new();
    loop {
        let from = match chars.next()? {
            ']' => return Some(set),
            '^' | '\\' => return None,
            c => c,
        };
        if chars.next_if_eq(&'-').is_none() {
            set.push((from, from));
        } else if chars.peek() == Some(&']') {
            set.extend([(from, from), ('-', '-')]);
        } else {
            set.push((from, chars.next()?));
        }
    }
}
