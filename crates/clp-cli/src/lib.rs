//! Command line entry points.
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "clp-cli", version, about = "Simulador didático de CLP")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Experiment used by the PID tuning assistant.
/// Output format of the project report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ReportFormat {
    #[value(name = "md", alias = "markdown")]
    Md,
    #[value(name = "csv")]
    Csv,
}

impl ReportFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Md => "md",
            Self::Csv => "csv",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Md => "Markdown",
            Self::Csv => "CSV",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum PidMethod {
    #[value(name = "degrau", alias = "step")]
    Step,
    #[value(name = "rele", alias = "relay")]
    Relay,
}

#[derive(clap::Subcommand)]
pub enum Command {
    #[command(about = "Executa um cenário TOML ou projeto RON e escreve o trace CSV.")]
    Run {
        scenario: PathBuf,
        #[arg(long, conflicts_with = "no_trace")]
        trace: Option<PathBuf>,
        #[arg(long)]
        no_trace: bool,
        #[arg(
            long,
            value_name = "NÍVEL",
            help = "Mostra a dica do nível (1 é a mais vaga) das asserções que falharam."
        )]
        hint: Option<usize>,
    },
    #[command(about = "Inicia o servidor Modbus TCP da planta simulada.")]
    Serve {
        scenario: PathBuf,
        #[arg(
            long,
            default_value = "127.0.0.1",
            help = "Endereço local para escuta."
        )]
        bind: std::net::IpAddr,
        #[arg(long, default_value_t = 5020)]
        port: u16,
        #[arg(long, help = "Permite escrita em comandos e memória de usuário.")]
        write: bool,
        #[arg(long, help = "Reproduz os eventos programados uma vez.")]
        play: bool,
    },
    #[command(
        name = "enip",
        about = "Inicia o servidor EtherNet/IP (CIP explícito) da planta simulada."
    )]
    Enip {
        scenario: PathBuf,
        #[arg(
            long,
            default_value = "127.0.0.1",
            help = "Endereço IPv4 local para escuta (padrão 127.0.0.1; use 0.0.0.0 só em rede de laboratório)."
        )]
        bind: std::net::Ipv4Addr,
        #[arg(
            long,
            default_value_t = 44818,
            help = "Porta TCP/UDP (padrão EtherNet/IP 44818)."
        )]
        port: u16,
        #[arg(
            long,
            help = "Permite escrita em tags de comando e memória de usuário."
        )]
        write: bool,
        #[arg(long, help = "Reproduz os eventos programados uma vez.")]
        play: bool,
    },
    #[command(
        name = "opcua",
        about = "Inicia o servidor OPC UA da planta simulada (somente leitura por padrão; escrita com --write)."
    )]
    Opcua {
        scenario: PathBuf,
        #[arg(
            long,
            default_value = "127.0.0.1",
            help = "Endereço IPv4 local para escuta (padrão 127.0.0.1; use 0.0.0.0 só em rede de laboratório)."
        )]
        bind: std::net::Ipv4Addr,
        #[arg(long, default_value_t = 4840, help = "Porta TCP (padrão OPC UA 4840).")]
        port: u16,
        #[arg(
            long,
            help = "Permite escrita em tags de comando e memória de usuário (saídas e sensores da planta continuam protegidos)."
        )]
        write: bool,
        #[arg(long, help = "Reproduz os eventos programados uma vez.")]
        play: bool,
    },
    #[command(
        about = "Publica a telemetria da planta em um broker MQTT (exige --features mqtt).",
        long_about = "Publica estado e sinais da planta em JSON. Usuário e senha vêm só das variáveis \
CLPSIM_MQTT_USER e CLPSIM_MQTT_PASSWORD. Esta versão não usa TLS: a senha só é aceita com broker local."
    )]
    Telemetry {
        scenario: PathBuf,
        #[arg(long, default_value = "127.0.0.1", help = "Endereço do broker.")]
        broker: String,
        #[arg(long, default_value_t = 1883)]
        port: u16,
        #[arg(long, default_value = "clpsim", help = "Prefixo do tópico.")]
        topic_prefix: String,
        #[arg(long, default_value = "clpsim", help = "Identificador do cliente.")]
        client_id: String,
        #[arg(long, default_value_t = 20, help = "Publica a cada N scans.")]
        every: u64,
        #[arg(long, help = "Reproduz os eventos programados uma vez.")]
        play: bool,
    },
    #[command(
        about = "Gera um relatório do projeto em Markdown ou CSV com tags, E/S, hardware, alarmes, receitas e referência cruzada."
    )]
    Report {
        #[arg(help = "Projeto .clpsim ou .ron.")]
        project: PathBuf,
        #[arg(
            long,
            value_enum,
            default_value_t = ReportFormat::Md,
            help = "Formato de saída: md (Markdown) ou csv."
        )]
        format: ReportFormat,
        #[arg(short, long, help = "Arquivo de saída. Sem ele, escreve na tela.")]
        output: Option<PathBuf>,
    },
    #[command(about = "Exporta um cenário, projeto ou programa Ladder em PLCopen XML.")]
    Export {
        input: PathBuf,
        #[arg(
            long,
            default_value = "siemens",
            help = "Perfil de um arquivo .ld avulso."
        )]
        profile: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    #[command(about = "Gera o esquema elétrico (comando e força) da fiação de um cenário em SVG.")]
    Schematic {
        scenario: PathBuf,
        #[arg(
            short,
            long,
            help = "Arquivo .svg de saída. Padrão: ao lado do cenário."
        )]
        output: Option<PathBuf>,
    },
    #[command(about = "Converte programa, fiação e cenários para um projeto RON em outro perfil.")]
    Convert {
        input: PathBuf,
        #[arg(long)]
        profile: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    #[command(about = "Executa os quatro scans de partida com selo.")]
    Demo {
        #[arg(long, default_value = "siemens", value_parser = ["siemens", "mitsubishi"])]
        profile: String,
    },
    #[command(about = "Caça-falhas: sorteia uma falha pela seed e pontua a resposta do aluno.")]
    Hunt {
        scenario: PathBuf,
        #[arg(long, help = "Seed que sorteia a falha escondida.")]
        seed: u64,
        #[arg(long, help = "Resposta no formato porta:falha, como thermal:overload.")]
        answer: Option<String>,
        #[arg(long, default_value_t = 0, help = "Segundos virtuais gastos na busca.")]
        seconds: u64,
        #[arg(long, default_value_t = 0, help = "Quantidade de forçamentos usados.")]
        forcings: u32,
    },
    #[command(about = "Corrige uma pasta de programas .ld de uma turma e escreve as notas em CSV.")]
    Grade {
        pasta: PathBuf,
        #[arg(
            long,
            help = "Cenário TOML ou RON, ou o id de uma aula embutida como motor."
        )]
        scenario: String,
        #[arg(short, long, help = "Arquivo CSV de saída. Sem ele, escreve na tela.")]
        output: Option<PathBuf>,
    },
    #[command(
        about = "Modo desafio: lista os desafios, cria o projeto inicial ou corrige uma solução."
    )]
    Challenge {
        #[arg(help = "Id do desafio. Sem ele, lista os desafios embutidos.")]
        id: Option<String>,
        #[arg(
            long,
            default_value = "iec",
            help = "Perfil do projeto inicial ou do .ld."
        )]
        profile: String,
        #[arg(long, help = "Grava o projeto inicial vazio neste arquivo .ron.")]
        start: Option<PathBuf>,
        #[arg(long, help = "Corrige este programa (.ld ou projeto .ron).")]
        program: Option<PathBuf>,
        #[arg(
            long,
            default_value_t = 0,
            help = "Dicas já usadas: mostra até este nível nos requisitos que falharam."
        )]
        hint: usize,
    },
    #[command(about = "Valida o texto Ladder com um perfil embutido ou um arquivo TOML.")]
    Check {
        program: PathBuf,
        #[arg(long, default_value = "siemens")]
        profile: String,
    },
    #[command(
        about = "Lista receitas de parâmetros do projeto ou aplica uma receita aos valores iniciais das tags."
    )]
    Recipe {
        project: PathBuf,
        #[arg(
            long,
            value_name = "NOME",
            help = "Aplica a receita nomeada ao projeto e salva os valores iniciais das tags."
        )]
        apply: Option<String>,
        #[arg(
            long,
            help = "Lista receitas de todas as plantas, não só a planta do cenário ativo."
        )]
        all: bool,
        #[arg(
            short,
            long,
            help = "Arquivo de saída ao aplicar. Padrão: sobrescreve o próprio projeto."
        )]
        output: Option<PathBuf>,
    },
    #[command(
        about = "Mostra, valida ou grava a configuração de hardware (rack, módulos e canais) do projeto."
    )]
    Hardware {
        #[arg(help = "Projeto .clpsim ou .ron. Opcional apenas com --catalog.")]
        project: Option<PathBuf>,
        #[arg(long, help = "Lista o catálogo de módulos disponível.")]
        catalog: bool,
        #[arg(
            long = "module",
            value_name = "SLOT:MODELO",
            action = clap::ArgAction::Append,
            help = "Instala um módulo no slot (1 a 8), como 1:di8. Repita para vários módulos."
        )]
        modules: Vec<String>,
        #[arg(
            long = "channel",
            value_name = "SLOT:CANAL:PARAM=VALOR",
            action = clap::ArgAction::Append,
            help = "Define parâmetro de canal: filter=10 (ms) ou range=4-20ma. Repita para vários canais."
        )]
        channels: Vec<String>,
        #[arg(
            long,
            value_name = "NOME",
            help = "Nome do rack ao configurar o hardware."
        )]
        rack: Option<String>,
        #[arg(long, help = "Remove a configuração de hardware do projeto.")]
        clear: bool,
        #[arg(
            short,
            long,
            help = "Arquivo de saída ao alterar. Padrão: sobrescreve o próprio projeto."
        )]
        output: Option<PathBuf>,
    },
    #[command(
        about = "Sugere ganhos PID a partir de um teste determinístico de degrau ou relé numa planta do cenário."
    )]
    PidTune {
        #[arg(help = "Cenário TOML ou projeto .ron/.clpsim com planta oven ou tank.")]
        scenario: PathBuf,
        #[arg(
            long,
            value_enum,
            default_value_t = PidMethod::Step,
            help = "Método do experimento: degrau (malha aberta) ou relé (realimentação; plantas com atraso)."
        )]
        method: PidMethod,
        #[arg(
            long,
            value_name = "VALOR",
            help = "Setpoint do teste de relé (padrão da planta)."
        )]
        setpoint: Option<f32>,
        #[arg(
            long,
            value_name = "%",
            help = "Saída de base do degrau, em % (padrão da planta)."
        )]
        output: Option<f32>,
        #[arg(
            long,
            value_name = "%",
            help = "Amplitude do degrau, em % (padrão da planta)."
        )]
        step: Option<f32>,
    },
}
